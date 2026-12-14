import CubbyClient
import SwiftUI

/// `Class → Notes` workspace:
/// 1. Top horizontal **Coverage Radar** strip (under-target students first; tap prefills `@Name `)
/// 2. Compact amber **Unsorted Notes** banner (when > 0) opening the queue sheet
/// 3. Fast one-handed Rust-backed quick-capture composer with above-keyboard `@Student`/`#domain`
///    chips, inline disambiguation pills, `Quote`/`Milestone`/`Star` toggles, and 1-tap `Unsorted`
/// 4. Day-grouped **Daily Log** feed supporting tap-to-edit and confirmed delete.
struct ClassNotesViewContent: View {
    @Bindable var store: ClassStore
    @FocusState private var isComposerFocused: Bool
    @State private var isUnsortedSheetPresented = false
    @State private var editingObservation: MobileObservation?
    @State private var captureErrorMessage: String?

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if !store.coverageRadar.isEmpty {
                    coverageRadarStrip
                }

                if store.unsortedBadgeCount > 0 {
                    unsortedBanner
                }

                quickCaptureComposerCard

                dailyLogSection
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(CubbyTheme.groupedBackground)
        .refreshable {
            await store.refresh()
        }
        .onAppear {
            if store.consumePendingComposerFocus() {
                isComposerFocused = true
            }
        }
        .onChange(of: store.pendingComposerFocus) { _, pending in
            if pending && store.consumePendingComposerFocus() {
                isComposerFocused = true
            }
        }
        .sheet(isPresented: $isUnsortedSheetPresented) {
            UnsortedNotesQueueSheet(store: store)
        }
        .sheet(item: $editingObservation) { obs in
            ObservationEditSheet(store: store, observation: obs)
        }
        .alert(
            "Couldn’t Save Note",
            isPresented: Binding(
                get: { captureErrorMessage != nil },
                set: { if !$0 { captureErrorMessage = nil } }
            )
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(captureErrorMessage ?? "")
        }
        #if os(iOS)
        .toolbar {
            ToolbarItemGroup(placement: .keyboard) {
                keyboardQuickInsertBar
            }
        }
        #endif
    }

    // MARK: - 1. Coverage Radar Strip

    private var coverageRadarStrip: some View {
        let underTargetCount = store.coverageRadar.filter(\.belowTarget).count
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Coverage Radar")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)

                Spacer()

                Text(
                    underTargetCount > 0
                        ? "\(underTargetCount) under target"
                        : "All on target"
                )
                .font(.caption.weight(.medium))
                .foregroundStyle(underTargetCount > 0 ? Color.orange : CubbyTheme.emerald)
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(store.coverageRadar, id: \.studentId) { item in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.prefillForStudent(item.mentionLabel) }
                        } label: {
                            HStack(spacing: 7) {
                                StudentAvatarView(
                                    name: item.shortName,
                                    colorToken: item.avatarColor,
                                    localImagePath: item.avatarLocalPath,
                                    size: 24
                                )

                                Text(item.shortName)
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(.primary)
                                    .lineLimit(1)

                                Text("\(item.observationCount)/\(item.target)")
                                    .font(.caption.weight(.semibold))
                                    .monospacedDigit()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule()
                                            .fill(
                                                item.belowTarget
                                                    ? Color.orange.opacity(0.18)
                                                    : CubbyTheme.emerald.opacity(0.16)
                                            )
                                    )
                                    .foregroundStyle(
                                        item.belowTarget ? Color.orange : CubbyTheme.emerald
                                    )
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                            .background(
                                Capsule()
                                    .fill(CubbyTheme.secondaryGroupedBackground)
                            )
                            .overlay(
                                Capsule()
                                    .strokeBorder(
                                        item.belowTarget
                                            ? Color.orange.opacity(0.35)
                                            : CubbyTheme.separator.opacity(0.6),
                                        lineWidth: 1
                                    )
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(
                            "\(item.shortName), \(item.observationCount) of \(item.target) observations"
                        )
                        .accessibilityIdentifier("cubby.class.radarChip.\(item.studentId)")
                    }
                }
                .padding(.vertical, 2)
            }
        }
        .accessibilityIdentifier("cubby.class.coverageRadar")
    }

    // MARK: - 2. Compact Amber Unsorted Notes Banner

    private var unsortedBanner: some View {
        let count = store.unsortedBadgeCount
        return Button {
            CubbyTheme.triggerSelectionHaptic()
            isUnsortedSheetPresented = true
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "tray.full.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.orange)

                Text(count == 1 ? "1 Unsorted Note waiting" : "\(count) Unsorted Notes waiting")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)

                Spacer()

                Text("Review")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.orange)

                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.orange.opacity(0.8))
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 11)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Color.orange.opacity(0.13))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(Color.orange.opacity(0.35), lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("cubby.class.unsortedBanner")
    }

    // MARK: - 3. Fast One-Handed Quick-Capture Composer

    private var quickCaptureComposerCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField(
                store.isUnsortedMode
                    ? "Dictate or jot a raw unsorted note…"
                    : "Log an observation… (@Student #domain)",
                text: Binding(
                    get: { store.draftText },
                    set: { newText in
                        store.setDraftText(newText)
                    }
                ),
                axis: .vertical
            )
            .focused($isComposerFocused)
            .lineLimit(2...6)
            .font(.body)
            .accessibilityIdentifier("cubby.class.composerTextField")

            if !store.isUnsortedMode,
               let ambiguous = store.parseResult?.ambiguousMentions,
               !ambiguous.isEmpty
            {
                disambiguationBanner(mentions: ambiguous)
            }

            if !store.isUnsortedMode,
               let unmatched = store.parseResult?.unmatchedMentions,
               !unmatched.isEmpty
            {
                unmatchedMentionBanner(mentions: unmatched)
            }

            if !store.isUnsortedMode, let parse = store.parseResult,
               !parse.matchedMentions.isEmpty || !parse.domainNames.isEmpty
            {
                parsedAttributionPreview(parse: parse)
            }

            inlineQuickInsertChipStrip

            Divider()

            HStack(spacing: 6) {
                if !store.isUnsortedMode {
                    composerTogglePill(
                        title: "Quote",
                        systemImage: "quote.opening",
                        isActive: store.isQuote,
                        tint: .indigo
                    ) {
                        store.isQuote.toggle()
                    }
                    composerTogglePill(
                        title: "Milestone",
                        systemImage: "flag.fill",
                        isActive: store.isMilestone,
                        tint: CubbyTheme.emerald
                    ) {
                        store.isMilestone.toggle()
                    }
                    composerTogglePill(
                        title: "Star",
                        systemImage: "star.fill",
                        isActive: store.isStarred,
                        tint: .orange
                    ) {
                        store.isStarred.toggle()
                    }
                }

                composerTogglePill(
                    title: "Unsorted",
                    systemImage: "tray.and.arrow.down.fill",
                    isActive: store.isUnsortedMode,
                    tint: .orange
                ) {
                    store.isUnsortedMode.toggle()
                }
                .accessibilityIdentifier("cubby.class.unsortedToggle")

                Spacer(minLength: 4)

                Button {
                    Task { await submitCapture() }
                } label: {
                    Group {
                        if store.isSubmittingCapture {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Text(store.isUnsortedMode ? "Save" : "Log")
                                .font(.subheadline.weight(.semibold))
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 7)
                }
                .buttonStyle(.borderedProminent)
                .tint(store.isUnsortedMode ? .orange : CubbyTheme.emerald)
                .disabled(!store.canSubmitCapture)
                .accessibilityIdentifier("cubby.class.submitCaptureButton")
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(
                    store.isUnsortedMode ? Color.orange.opacity(0.45) : CubbyTheme.separator.opacity(0.5),
                    lineWidth: 1
                )
        )
    }

    private func disambiguationBanner(mentions: [MobileAmbiguousMention]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(mentions.enumerated()), id: \.offset) { _, mention in
                VStack(alignment: .leading, spacing: 5) {
                    Label("Which student is \(mention.rawToken)?", systemImage: "questionmark.circle.fill")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.orange)

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ForEach(mention.candidates, id: \.studentId) { candidate in
                                Button {
                                    CubbyTheme.triggerSelectionHaptic()
                                    Task {
                                        await store.resolveAmbiguousMention(mention, candidate: candidate)
                                    }
                                } label: {
                                    Text(candidate.fullName)
                                        .font(.caption.weight(.semibold))
                                        .padding(.horizontal, 10)
                                        .padding(.vertical, 5)
                                        .background(Capsule().fill(Color.orange.opacity(0.18)))
                                        .foregroundStyle(.primary)
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("cubby.class.disambiguate.\(candidate.studentId)")
                            }
                        }
                    }
                }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(Color.orange.opacity(0.10))
        )
    }

    private func unmatchedMentionBanner(mentions: [MobileUnmatchedMention]) -> some View {
        let tokens = mentions.map(\.rawToken).joined(separator: ", ")
        return HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.caption)
                .foregroundStyle(.orange)
            Text("Unknown mention \(tokens)")
                .font(.caption)
                .foregroundStyle(.secondary)
            Spacer()
            Button("Use Unsorted") {
                store.isUnsortedMode = true
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(.orange)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(Color.orange.opacity(0.08))
        )
    }

    private func parsedAttributionPreview(parse: MobileQuickCaptureParseResult) -> some View {
        var seenStudentIds = Set<String>()
        let uniqueMentions = parse.matchedMentions.filter { seenStudentIds.insert($0.studentId).inserted }
        var seenDomains = Set<String>()
        let uniqueDomains = parse.domainNames.filter { seenDomains.insert($0.lowercased()).inserted }
        let unmatchedLower = Set(parse.unmatchedDomainNames.map { $0.lowercased() })

        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(uniqueMentions, id: \.studentId) { match in
                    Text("@\(match.readableName)")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(CubbyTheme.emerald.opacity(0.15)))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                }
                ForEach(uniqueDomains, id: \.self) { domainName in
                    let isUnmatched = unmatchedLower.contains(domainName.lowercased())
                    if isUnmatched {
                        Label("#\(domainName) (not in domains)", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(Capsule().fill(Color.orange.opacity(0.16)))
                            .overlay(
                                Capsule()
                                    .strokeBorder(Color.orange.opacity(0.45), lineWidth: 1)
                            )
                            .foregroundStyle(.orange)
                            .accessibilityLabel("Unmatched Learning Domain \(domainName), will not be saved")
                            .accessibilityIdentifier("cubby.class.unmatchedDomain.\(domainName)")
                    } else {
                        Text("#\(domainName)")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(Capsule().fill(Color.secondary.opacity(0.14)))
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
    }

    private var inlineQuickInsertChipStrip: some View {
        quickInsertChipsScrollView
    }

    private var keyboardQuickInsertBar: some View {
        HStack(spacing: 8) {
            quickInsertChipsScrollView
            Button("Done") {
                isComposerFocused = false
            }
            .font(.subheadline.weight(.semibold))
        }
    }

    private var quickInsertChipsScrollView: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                if let ac = store.autocompleteState, ac.trigger != nil, !ac.suggestions.isEmpty {
                    ForEach(ac.suggestions, id: \.id) { suggestion in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.applyAutocompleteSuggestion(suggestion) }
                        } label: {
                            let prefix = ac.trigger?.kind == .student ? "@" : "#"
                            Text("\(prefix)\(suggestion.label)")
                                .font(.caption.weight(.semibold))
                                .padding(.horizontal, 9)
                                .padding(.vertical, 5)
                                .background(
                                    Capsule()
                                        .fill(
                                            ac.trigger?.kind == .student
                                                ? CubbyTheme.emerald.opacity(0.16)
                                                : Color.secondary.opacity(0.15)
                                        )
                                )
                                .foregroundStyle(.primary)
                        }
                        .buttonStyle(.plain)
                    }
                } else {
                    // Quick-insert students (ordered under-target first via radar) + domains
                    let orderedStudents = orderedQuickInsertStudents
                    ForEach(orderedStudents, id: \.id) { student in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.insertStudentChip(student) }
                        } label: {
                            Text("@\(student.shortName)")
                                .font(.caption.weight(.medium))
                                .padding(.horizontal, 9)
                                .padding(.vertical, 5)
                                .background(Capsule().fill(CubbyTheme.emerald.opacity(0.12)))
                                .foregroundStyle(CubbyTheme.accentEmphasis)
                        }
                        .buttonStyle(.plain)
                    }

                    ForEach(store.domains, id: \.id) { domain in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.insertDomainChip(domain) }
                        } label: {
                            Text("#\(domain.name)")
                                .font(.caption.weight(.medium))
                                .padding(.horizontal, 9)
                                .padding(.vertical, 5)
                                .background(
                                    Capsule()
                                        .fill(CubbyTheme.color(for: domain.color).opacity(0.14))
                                )
                                .foregroundStyle(CubbyTheme.color(for: domain.color))
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    private var orderedQuickInsertStudents: [MobileStudentSummary] {
        let studentById = Dictionary(uniqueKeysWithValues: store.students.map { ($0.id, $0) })
        let radarOrdered = store.coverageRadar.compactMap { studentById[$0.studentId] }
        return radarOrdered.isEmpty ? store.students : radarOrdered
    }

    private func composerTogglePill(
        title: String,
        systemImage: String,
        isActive: Bool,
        tint: Color,
        action: @escaping () -> Void
    ) -> some View {
        Button {
            CubbyTheme.triggerSelectionHaptic()
            action()
        } label: {
            Label(title, systemImage: systemImage)
                .labelStyle(.iconOnly)
                .font(.caption.weight(.semibold))
                .frame(minWidth: 32, minHeight: 30)
                .padding(.horizontal, 4)
                .background(
                    Capsule()
                        .fill(isActive ? tint.opacity(0.22) : Color.secondary.opacity(0.10))
                )
                .foregroundStyle(isActive ? tint : .secondary)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(isActive ? .isSelected : [])
    }

    private func submitCapture() async {
        do {
            _ = try await store.submitQuickCapture()
            CubbyTheme.triggerSuccessHaptic()
        } catch {
            captureErrorMessage = error.localizedDescription
        }
    }

    // MARK: - 4. Day-Grouped Daily Log Feed

    @ViewBuilder
    private var dailyLogSection: some View {
        let sections = store.dayGroupedObservations
        if sections.isEmpty {
            VStack(spacing: 8) {
                Image(systemName: "note.text")
                    .font(.title2)
                    .foregroundStyle(.secondary)
                Text("No observations yet")
                    .font(.subheadline.weight(.semibold))
                Text("Tap a student in the Coverage Radar or type @Student above to capture a moment.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 28)
        } else {
            ForEach(sections) { section in
                VStack(alignment: .leading, spacing: 8) {
                    Text(section.title)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .textCase(.uppercase)
                        .padding(.top, 4)

                    ForEach(section.observations, id: \.id) { obs in
                        ObservationRowCard(observation: obs) {
                            editingObservation = obs
                        }
                    }
                }
            }
        }
    }
}

// MARK: - Observation Row Card

struct ObservationRowCard: View {
    let observation: MobileObservation
    let onTap: () -> Void

    var body: some View {
        Button(action: onTap) {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 6) {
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

                    Spacer()

                    HStack(spacing: 5) {
                        if observation.isQuote {
                            Image(systemName: "quote.opening")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.indigo)
                                .accessibilityLabel("Quote")
                        }
                        if observation.isMilestone {
                            Image(systemName: "flag.fill")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(CubbyTheme.emerald)
                                .accessibilityLabel("Milestone")
                        }
                        if observation.starred {
                            Image(systemName: "star.fill")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.orange)
                                .accessibilityLabel("Starred")
                        }
                    }
                }

                Text(observation.rawText)
                    .font(observation.isQuote ? .body.italic() : .body)
                    .foregroundStyle(.primary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)

                if observation.contextText != nil || !observation.domains.isEmpty {
                    HStack(spacing: 6) {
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
                                .lineLimit(1)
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
                    Section("Students") {
                        ForEach(store.students, id: \.id) { student in
                            Button {
                                toggle(&selectedStudentIds, id: student.id)
                            } label: {
                                HStack {
                                    Text(student.fullName)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                    if selectedStudentIds.contains(student.id) {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(CubbyTheme.emerald)
                                    }
                                }
                            }
                        }
                    }
                }

                if !store.domains.isEmpty {
                    Section("Learning Domains") {
                        ForEach(store.domains, id: \.id) { domain in
                            Button {
                                toggle(&selectedDomainIds, id: domain.id)
                            } label: {
                                HStack {
                                    Circle()
                                        .fill(CubbyTheme.color(for: domain.color))
                                        .frame(width: 8, height: 8)
                                    Text(domain.name)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                    if selectedDomainIds.contains(domain.id) {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(CubbyTheme.emerald)
                                    }
                                }
                            }
                        }
                    }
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
                        Text("This removes the observation from your Daily Log and Coverage Radar.")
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

    private func toggle(_ set: inout Set<String>, id: String) {
        if set.contains(id) {
            set.remove(id)
        } else {
            set.insert(id)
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
            errorMessage = error.localizedDescription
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
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Unsorted Notes Queue Sheet & Promote Sheet

struct UnsortedNotesQueueSheet: View {
    @Bindable var store: ClassStore
    @Environment(\.dismiss) private var dismiss
    @State private var promotingNote: MobileUnsortedNote?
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
                            Label("Triage with Gemini", systemImage: "sparkles")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(CubbyTheme.emerald)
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
                            Text(note.rawText)
                                .font(.body)
                                .foregroundStyle(.primary)

                            HStack(spacing: 12) {
                                Button {
                                    CubbyTheme.triggerSelectionHaptic()
                                    promotingNote = note
                                } label: {
                                    Label("Promote", systemImage: "arrow.up.circle.fill")
                                        .font(.caption.weight(.semibold))
                                }
                                .buttonStyle(.borderedProminent)
                                .tint(CubbyTheme.emerald)
                                .controlSize(.small)

                                Button(role: .destructive) {
                                    notePendingDismiss = note
                                } label: {
                                    Label("Dismiss", systemImage: "trash")
                                        .font(.caption.weight(.semibold))
                                }
                                .buttonStyle(.bordered)
                                .controlSize(.small)

                                Spacer()

                                Text(CubbyISODate.readableDateLabel(from: String(note.capturedAt.prefix(10))))
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .padding(.vertical, 4)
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
            .sheet(item: $promotingNote) { note in
                PromoteUnsortedNoteSheet(store: store, note: note)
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
            errorMessage = error.localizedDescription
        }
    }
}

private struct PromoteUnsortedNoteSheet: View {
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
        NavigationStack {
            Form {
                Section("Observation Text") {
                    TextField("Observation", text: $rawText, axis: .vertical)
                        .lineLimit(3...8)
                    TextField("Context (optional)", text: $contextText)
                }

                Section("Flags") {
                    Toggle("Quote", isOn: $isQuote)
                    Toggle("Milestone", isOn: $isMilestone)
                    Toggle("Starred", isOn: $starred)
                }

                if !store.students.isEmpty {
                    Section("Students") {
                        ForEach(store.students, id: \.id) { student in
                            Button {
                                toggle(&selectedStudentIds, id: student.id)
                            } label: {
                                HStack {
                                    Text(student.fullName)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                    if selectedStudentIds.contains(student.id) {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(CubbyTheme.emerald)
                                    }
                                }
                            }
                        }
                    }
                }

                if !store.domains.isEmpty {
                    Section("Learning Domains") {
                        ForEach(store.domains, id: \.id) { domain in
                            Button {
                                toggle(&selectedDomainIds, id: domain.id)
                            } label: {
                                HStack {
                                    Circle()
                                        .fill(CubbyTheme.color(for: domain.color))
                                        .frame(width: 8, height: 8)
                                    Text(domain.name)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                    if selectedDomainIds.contains(domain.id) {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(CubbyTheme.emerald)
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("Promote to Observation")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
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
                    if !parsed.studentIds.isEmpty {
                        selectedStudentIds = Set(parsed.studentIds)
                    }
                    if !parsed.resolvedDomainIds.isEmpty {
                        selectedDomainIds = Set(parsed.resolvedDomainIds)
                    }
                    let cleaned = parsed.body.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !cleaned.isEmpty {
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
    }

    private func toggle(_ set: inout Set<String>, id: String) {
        if set.contains(id) {
            set.remove(id)
        } else {
            set.insert(id)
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
            errorMessage = error.localizedDescription
        }
    }
}

