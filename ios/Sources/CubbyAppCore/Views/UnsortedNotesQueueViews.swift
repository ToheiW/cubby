import CubbyClient
import SwiftUI

// MARK: - Unsorted Notes Queue Sheet & Pushed Promote View

struct UnsortedNotesQueueSheet: View {
    @Bindable var store: ClassStore
    @Environment(\.dismiss) private var dismiss
    @State private var notePendingDismiss: MobileUnsortedNote?
    @State private var errorMessage: String?

    var body: some View {
        NavigationStack {
            List {
                if store.onRequestTriageWithGemini != nil && !store.unsortedNotes.isEmpty {
                    Section {
                        Button {
                            CubbyTheme.triggerLightImpactHaptic()
                            dismiss()
                            store.requestTriageWithGemini()
                        } label: {
                            VStack(alignment: .leading, spacing: 3) {
                                Label("Triage with Gemini", systemImage: "sparkles")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(CubbyTheme.accentEmphasis)
                                Text("Suggest Students, Learning Domains, and cleaned text for waiting notes.")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .padding(.vertical, 2)
                        }
                        .accessibilityIdentifier("cubby.class.triageWithGeminiButton")
                    }
                }

                if store.unsortedNotes.isEmpty {
                    ContentUnavailableView(
                        "All Caught Up",
                        systemImage: "checkmark.circle",
                        description: Text("No Unsorted Notes waiting.")
                    )
                } else {
                    ForEach(store.unsortedNotes, id: \.id) { note in
                        VStack(alignment: .leading, spacing: 10) {
                            HStack(alignment: .firstTextBaseline) {
                                Text(note.rawText)
                                    .font(.body)
                                    .foregroundStyle(.primary)
                                Spacer(minLength: 8)
                                Text(CubbyISODate.readableDateLabel(from: String(note.capturedAt.prefix(10))))
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }

                            HStack(spacing: 12) {
                                NavigationLink {
                                    PromoteUnsortedNoteView(store: store, note: note)
                                } label: {
                                    Label("Promote to Observation", systemImage: "arrow.up.circle.fill")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(CubbyTheme.accentEmphasis)
                                        .frame(minHeight: 44)
                                }

                                Spacer()

                                Button(role: .destructive) {
                                    notePendingDismiss = note
                                } label: {
                                    Image(systemName: "trash")
                                        .font(.subheadline)
                                        .frame(minWidth: 44, minHeight: 44)
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.borderless)
                                .accessibilityLabel("Dismiss Unsorted Note")
                            }
                        }
                        .padding(.vertical, 4)
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button(role: .destructive) {
                                notePendingDismiss = note
                            } label: {
                                Label("Dismiss", systemImage: "trash")
                            }
                        }
                    }
                }
            }
            .navigationTitle("Unsorted Notes")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .confirmationDialog(
                "Dismiss Unsorted Note?",
                isPresented: Binding(
                    get: { notePendingDismiss != nil },
                    set: { if !$0 { notePendingDismiss = nil } }
                ),
                titleVisibility: .visible
            ) {
                Button("Dismiss Note", role: .destructive) {
                    if let target = notePendingDismiss {
                        notePendingDismiss = nil
                        Task { await performDismiss(target) }
                    }
                }
            } message: {
                Text("This permanently discards the raw note without logging an Observation.")
            }
            .alert(
                "Couldn’t Dismiss Note",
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

    private func performDismiss(_ note: MobileUnsortedNote) async {
        do {
            try await store.dismissUnsortedNote(id: note.id)
            CubbyTheme.triggerLightImpactHaptic()
        } catch {
            errorMessage = friendlyClassNotesError(
                error,
                fallback: "Couldn’t dismiss this Unsorted Note. Please try again."
            )
        }
    }
}

private struct PromoteUnsortedNoteView: View {
    let store: ClassStore
    let note: MobileUnsortedNote
    @Environment(\.dismiss) private var dismiss

    @State private var rawText: String
    @State private var selectedStudentIds: Set<String> = []
    @State private var selectedDomainIds: Set<String> = []
    @State private var isQuote = false
    @State private var isMilestone = false
    @State private var starred = false
    @State private var contextText = ""
    @State private var isSaving = false
    @State private var errorMessage: String?

    init(store: ClassStore, note: MobileUnsortedNote) {
        self.store = store
        self.note = note
        _rawText = State(initialValue: note.rawText)
    }

    var body: some View {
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
        }
        .navigationTitle("Promote to Observation")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Promote") {
                    Task { await promote() }
                }
                .disabled(rawText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
            }
        }
        .task {
            // Pre-parse any @Student or #domain mentions present in the raw note via Rust.
            if let parsed = try? await store.parseRawTextForActiveClass(note.rawText) {
                if selectedStudentIds.isEmpty && !parsed.studentIds.isEmpty {
                    selectedStudentIds = Set(parsed.studentIds)
                }
                if selectedDomainIds.isEmpty && !parsed.resolvedDomainIds.isEmpty {
                    selectedDomainIds = Set(parsed.resolvedDomainIds)
                }
                let cleaned = parsed.body.trimmingCharacters(in: .whitespacesAndNewlines)
                // Only replace rawText if the teacher has not already started editing it.
                if rawText == note.rawText, !cleaned.isEmpty {
                    rawText = cleaned
                }
            }
        }
        .alert(
            "Couldn’t Promote Note",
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

    private func promote() async {
        isSaving = true
        defer { isSaving = false }
        let trimmedContext = contextText.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            _ = try await store.promoteUnsortedNote(
                PromoteMobileUnsortedNoteInput(
                    noteId: note.id,
                    rawText: rawText,
                    studentIds: Array(selectedStudentIds),
                    domainIds: Array(selectedDomainIds),
                    isQuote: isQuote,
                    isMilestone: isMilestone,
                    starred: starred,
                    contextText: trimmedContext.isEmpty ? nil : trimmedContext,
                    observedAt: nil
                )
            )
            CubbyTheme.triggerSuccessHaptic()
            dismiss()
        } catch {
            errorMessage = friendlyClassNotesError(
                error,
                fallback: "Couldn’t promote this Unsorted Note. Please try again."
            )
        }
    }
}
