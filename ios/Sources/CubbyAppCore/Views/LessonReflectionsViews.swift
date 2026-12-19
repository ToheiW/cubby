import CubbyClient
import Foundation
import SwiftUI

/// Presentation metadata for `MobileLessonReflectionSignal` chips (`ADR-0021`).
public extension MobileLessonReflectionSignal {
    nonisolated static let allOrdered: [MobileLessonReflectionSignal] = [
        .workedWell,
        .tooLong,
        .tooHard,
        .tooEasy,
        .needsTweak,
    ]

    nonisolated var label: String {
        switch self {
        case .workedWell: "Worked well"
        case .tooLong: "Too long"
        case .tooHard: "Too hard"
        case .tooEasy: "Too easy"
        case .needsTweak: "Needs tweak"
        }
    }

    nonisolated var systemImage: String {
        switch self {
        case .workedWell: "hand.thumbsup.fill"
        case .tooLong: "clock.badge.exclamationmark"
        case .tooHard: "chart.line.uptrend.xyaxis"
        case .tooEasy: "chart.line.downtrend.xyaxis"
        case .needsTweak: "slider.horizontal.3"
        }
    }
}

/// Identifies a **Lesson Reflection** composer presentation (e.g. from a Timetable Slot or Lesson Detail).
public nonisolated struct LessonReflectionDraftTarget: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let lessonId: String
    public let lessonTitle: String
    public let defaultTaughtOn: String?
    public let defaultClassId: String?
    public let editingReflection: MobileLessonReflection?

    public init(
        lessonId: String,
        lessonTitle: String,
        defaultTaughtOn: String? = nil,
        defaultClassId: String? = nil,
        editingReflection: MobileLessonReflection? = nil
    ) {
        self.id = editingReflection?.id ?? "new:\(lessonId):\(defaultTaughtOn ?? "today")"
        self.lessonId = lessonId
        self.lessonTitle = lessonTitle
        self.defaultTaughtOn = defaultTaughtOn
        self.defaultClassId = defaultClassId
        self.editingReflection = editingReflection
    }
}

/// Quiet chip row displaying a **Lesson Reflection**'s selected quick signals.
struct LessonReflectionSignalChipsRow: View {
    let signals: [MobileLessonReflectionSignal]

    var body: some View {
        if !signals.isEmpty {
            FlowLayout(spacing: 6) {
                ForEach(signals, id: \.self) { signal in
                    HStack(spacing: 4) {
                        Image(systemName: signal.systemImage)
                            .font(.caption2)
                        Text(signal.label)
                            .font(.caption.weight(.medium))
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(
                        Capsule().fill(
                            signal == .workedWell
                                ? CubbyTheme.emerald.opacity(0.14)
                                : CubbyTheme.accent.opacity(0.12)
                        )
                    )
                    .foregroundStyle(
                        signal == .workedWell ? CubbyTheme.emerald : CubbyTheme.accentEmphasis
                    )
                }
            }
        }
    }
}

/// Compact read-only card row for one dated **Lesson Reflection** inside `LessonDetailView`.
struct LessonReflectionRow: View {
    let reflection: MobileLessonReflection
    let onTap: () -> Void

    var body: some View {
        Button(action: onTap) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(CubbyISODate.readableDateLabel(from: reflection.taughtOn))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.primary)

                    if !reflection.relativeAge.isEmpty {
                        Text("· \(reflection.relativeAge)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }

                    Spacer(minLength: 4)

                    Text(classBadgeText)
                        .font(.caption2.weight(.medium))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(Capsule().fill(CubbyTheme.tertiaryGroupedBackground))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                LessonReflectionSignalChipsRow(signals: reflection.signals)

                let trimmedNotes = reflection.notes.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmedNotes.isEmpty {
                    Text(trimmedNotes)
                        .font(.subheadline)
                        .foregroundStyle(.primary)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(.vertical, 4)
            .frame(minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("cubby.lessonReflection.row.\(reflection.id)")
    }

    private var classBadgeText: String {
        if let name = reflection.className, !name.isEmpty {
            return reflection.cohortRelation == .archivedClass ? "\(name) (archived)" : name
        }
        return "Unlinked"
    }
}

/// Fast 15-second composer sheet for creating or editing a **Lesson Reflection** (`ADR-0021`).
///
/// Always prefills the active **Class** ID on create (since FFI `create_lesson_reflection`
/// treats `nil` as unlinked), while letting the teacher switch or unlink the **Class**.
public struct LessonReflectionComposerSheet: View {
    @Environment(\.dismiss) private var dismiss

    public let target: LessonReflectionDraftTarget
    public let client: CubbyClient
    public let availableClasses: [MobileClassSummary]
    public let onSaved: (MobileLessonReflection) -> Void
    public let onDeleted: ((String) -> Void)?

    @State private var selectedSignals: Set<MobileLessonReflectionSignal>
    @State private var notes: String
    @State private var taughtOnDate: Date
    @State private var selectedClassId: String?
    @State private var resolvedClasses: [MobileClassSummary]
    @State private var isSaving = false
    @State private var isDeleting = false
    @State private var confirmDelete = false
    @State private var errorMessage: String?

    public init(
        target: LessonReflectionDraftTarget,
        client: CubbyClient,
        availableClasses: [MobileClassSummary] = [],
        onSaved: @escaping (MobileLessonReflection) -> Void,
        onDeleted: ((String) -> Void)? = nil
    ) {
        self.target = target
        self.client = client
        self.availableClasses = availableClasses
        self.onSaved = onSaved
        self.onDeleted = onDeleted

        if let existing = target.editingReflection {
            _selectedSignals = State(initialValue: Set(existing.signals))
            _notes = State(initialValue: existing.notes)
            _taughtOnDate = State(initialValue: Self.dateFromISO(existing.taughtOn) ?? Date())
            _selectedClassId = State(initialValue: existing.classId)
        } else {
            _selectedSignals = State(initialValue: [])
            _notes = State(initialValue: "")
            _taughtOnDate = State(
                initialValue: target.defaultTaughtOn.flatMap(Self.dateFromISO) ?? Date()
            )
            _selectedClassId = State(
                initialValue: target.defaultClassId ?? availableClasses.first?.id
            )
        }
        _resolvedClasses = State(initialValue: availableClasses)
    }

    private var isEditing: Bool { target.editingReflection != nil }

    private var isValid: Bool {
        !selectedSignals.isEmpty || !notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    public var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(target.lessonTitle)
                        .font(.headline)
                        .foregroundStyle(.primary)
                } header: {
                    Text("Lesson")
                }

                Section {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 120), spacing: 8)],
                        alignment: .leading,
                        spacing: 8
                    ) {
                        ForEach(MobileLessonReflectionSignal.allOrdered, id: \.self) { signal in
                            signalChipButton(signal)
                        }
                    }
                    .padding(.vertical, 4)
                } header: {
                    Text("How did it land?")
                }

                Section {
                    TextField(
                        "What landed, or what to tweak next time?",
                        text: $notes,
                        axis: .vertical
                    )
                    .lineLimit(4 ... 8)
                    .accessibilityIdentifier("cubby.lessonReflection.notesField")
                } header: {
                    Text("Notes")
                } footer: {
                    Text("Pick at least one signal or add a quick note. Reflections stay internal and are treated as soft planning hints.")
                }

                Section("Details") {
                    DatePicker(
                        "Date taught",
                        selection: $taughtOnDate,
                        displayedComponents: .date
                    )
                    .accessibilityIdentifier("cubby.lessonReflection.datePicker")

                    Picker(
                        "Class",
                        selection: Binding(
                            get: { selectedClassId ?? "" },
                            set: { selectedClassId = $0.isEmpty ? nil : $0 }
                        )
                    ) {
                        Text("Unlinked (no Class)").tag("")
                        ForEach(resolvedClasses, id: \.id) { cls in
                            Text(cls.name).tag(cls.id)
                        }
                        if let currentId = selectedClassId,
                           !currentId.isEmpty,
                           !resolvedClasses.contains(where: { $0.id == currentId })
                        {
                            Text(target.editingReflection?.className ?? "Archived Class")
                                .tag(currentId)
                        }
                    }
                    .accessibilityIdentifier("cubby.lessonReflection.classPicker")
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }

                if isEditing, onDeleted != nil {
                    Section {
                        Button(role: .destructive) {
                            confirmDelete = true
                        } label: {
                            Label("Delete Reflection", systemImage: "trash")
                                .frame(maxWidth: .infinity, alignment: .center)
                        }
                        .disabled(isSaving || isDeleting)
                        .accessibilityIdentifier("cubby.lessonReflection.deleteButton")
                    }
                }
            }
            .disabled(isSaving || isDeleting)
            .navigationTitle(isEditing ? "Edit Reflection" : "Reflect on Lesson")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .disabled(isSaving || isDeleting)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await save() }
                    }
                    .disabled(!isValid || isSaving || isDeleting)
                    .accessibilityIdentifier("cubby.lessonReflection.saveButton")
                }
            }
            .confirmationDialog(
                "Delete this Lesson Reflection?",
                isPresented: $confirmDelete,
                titleVisibility: .visible
            ) {
                Button("Delete Reflection", role: .destructive) {
                    Task { await delete() }
                }
            }
            .task {
                if resolvedClasses.isEmpty {
                    if let view = try? await client.classNotes(classId: nil, todayOverride: nil) {
                        resolvedClasses = view.activeClasses
                        if !isEditing && selectedClassId == nil {
                            selectedClassId = view.selectedClass?.id
                        }
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .tint(CubbyTheme.emerald)
    }

    private func signalChipButton(_ signal: MobileLessonReflectionSignal) -> some View {
        let isSelected = selectedSignals.contains(signal)
        let activeColor = signal == .workedWell ? CubbyTheme.emerald : CubbyTheme.accent
        return Button {
            CubbyTheme.triggerSelectionHaptic()
            if isSelected {
                selectedSignals.remove(signal)
            } else {
                selectedSignals.insert(signal)
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: signal.systemImage)
                    .font(.caption.weight(.semibold))
                Text(signal.label)
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .padding(.horizontal, 10)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(isSelected ? activeColor.opacity(0.18) : CubbyTheme.tertiaryGroupedBackground)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(isSelected ? activeColor : Color.clear, lineWidth: 1.5)
            )
            .foregroundStyle(isSelected ? activeColor : .primary)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
        .accessibilityIdentifier("cubby.lessonReflection.signal.\(signal.label)")
    }

    private func save() async {
        guard isValid else { return }
        isSaving = true
        errorMessage = nil
        defer { isSaving = false }

        let orderedSignals = MobileLessonReflectionSignal.allOrdered.filter {
            selectedSignals.contains($0)
        }
        let taughtOnISO = Self.isoString(from: taughtOnDate)
        let trimmedNotes = notes.trimmingCharacters(in: .whitespacesAndNewlines)

        do {
            if let existing = target.editingReflection {
                let updated = try await client.updateLessonReflection(
                    UpdateMobileLessonReflectionInput(
                        id: existing.id,
                        classId: selectedClassId,
                        clearClassId: selectedClassId == nil,
                        taughtOn: taughtOnISO,
                        signals: orderedSignals,
                        notes: trimmedNotes
                    )
                )
                CubbyTheme.triggerSuccessHaptic()
                onSaved(updated)
                dismiss()
            } else {
                let created = try await client.createLessonReflection(
                    CreateMobileLessonReflectionInput(
                        lessonId: target.lessonId,
                        classId: selectedClassId,
                        taughtOn: taughtOnISO,
                        signals: orderedSignals,
                        notes: trimmedNotes.isEmpty ? nil : trimmedNotes
                    )
                )
                CubbyTheme.triggerSuccessHaptic()
                onSaved(created)
                dismiss()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func delete() async {
        guard let existing = target.editingReflection else { return }
        isDeleting = true
        errorMessage = nil
        defer { isDeleting = false }

        do {
            try await client.deleteLessonReflection(reflectionId: existing.id)
            CubbyTheme.triggerLightImpactHaptic()
            onDeleted?(existing.id)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private static func dateFromISO(_ iso: String) -> Date? {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.date(from: iso)
    }

    private static func isoString(from date: Date) -> String {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.string(from: date)
    }
}

/// Simple wrapping horizontal layout for signal chips.
private struct FlowLayout: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > maxWidth {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
        return CGSize(width: min(maxWidth, x), height: y + rowHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        var y = bounds.minY
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX {
                x = bounds.minX
                y += rowHeight + spacing
                rowHeight = 0
            }
            subview.place(
                at: CGPoint(x: x, y: y),
                proposal: ProposedViewSize(size)
            )
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}
