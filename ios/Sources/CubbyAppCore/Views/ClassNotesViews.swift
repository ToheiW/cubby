import CubbyClient
import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

/// `Class → Notes` workspace:
/// 1. Top horizontal **Coverage Radar** strip (under-target students first; tap prefills `@Name `)
/// 2. Compact high-contrast **Unsorted Notes** banner (when > 0) opening the queue sheet
/// 3. Fast one-handed Rust-backed quick-capture composer with labeled 44pt controls,
///    above-keyboard `@Student`/`#domain` autocomplete, actionable disambiguation & recovery,
///    and clear Unsorted mode / submission confirmation
/// 4. Day-grouped **Daily Log** feed with wrapping pills, timestamps, quick context actions,
///    tap-to-edit, and confirmed delete.
struct ClassNotesViewContent: View {
    @Bindable var store: ClassStore
    @FocusState private var isComposerFocused: Bool
    @State private var isUnsortedSheetPresented = false
    @State private var editingObservation: MobileObservation?
    @State private var observationPendingDelete: MobileObservation?
    @State private var captureErrorMessage: String?
    @State private var captureConfirmationMessage: String?
    @State private var confirmationDismissTask: Task<Void, Never>?
    @State private var isRadarInfoPresented = false
    @State private var isComposerVisible = true

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ScrollViewReader { scrollProxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    if !store.coverageRadar.isEmpty {
                        coverageRadarStrip
                    }

                    if store.unsortedBadgeCount > 0 {
                        unsortedBanner
                    }

                    quickCaptureComposerCard
                        .id("cubby.class.composerAnchor")
                        .onAppear { isComposerVisible = true }
                        .onDisappear { isComposerVisible = false }

                    if let confirmation = captureConfirmationMessage {
                        captureConfirmationBanner(message: confirmation)
                    }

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
            .overlay(alignment: .bottomTrailing) {
                if !isComposerVisible && !isComposerFocused {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.25)) {
                            scrollProxy.scrollTo("cubby.class.composerAnchor", anchor: .top)
                        }
                        isComposerFocused = true
                    } label: {
                        Label("Log Observation", systemImage: "square.and.pencil")
                            .font(.subheadline.weight(.semibold))
                            .padding(.horizontal, 16)
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(.capsule)
                    .tint(CubbyTheme.emerald)
                    .shadow(color: Color.black.opacity(0.14), radius: 8, x: 0, y: 4)
                    .padding(.trailing, 16)
                    .padding(.bottom, 16)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                    .accessibilityIdentifier("cubby.class.floatingLogButton")
                }
            }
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
        .onDisappear {
            confirmationDismissTask?.cancel()
            confirmationDismissTask = nil
        }
        .sheet(isPresented: $isUnsortedSheetPresented) {
            UnsortedNotesQueueSheet(store: store)
        }
        .sheet(item: $editingObservation) { obs in
            ObservationEditSheet(store: store, observation: obs)
        }
        .confirmationDialog(
            "Delete this Observation?",
            isPresented: Binding(
                get: { observationPendingDelete != nil },
                set: { if !$0 { observationPendingDelete = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button("Delete Observation", role: .destructive) {
                if let target = observationPendingDelete {
                    observationPendingDelete = nil
                    Task { await deleteObservationFromFeed(target) }
                }
            }
        } message: {
            Text("This removes the Observation from your Daily Log and Coverage Radar.")
        }
        .alert(
            store.isUnsortedMode ? "Couldn’t Save Unsorted Note" : "Couldn’t Save Observation",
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
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Text("Coverage Radar")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)

                Button {
                    isRadarInfoPresented = true
                } label: {
                    Image(systemName: "info.circle")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .frame(minWidth: 32, minHeight: 32)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("About Coverage Radar")
                .popover(isPresented: $isRadarInfoPresented) {
                    Text(
                        "Counts Observations since each Student’s last Monthly Report (or the last 30 days). Tap a Student to prefill @Name."
                    )
                    .font(.footnote)
                    .foregroundStyle(.primary)
                    .padding(14)
                    .frame(maxWidth: 280)
                    .presentationCompactAdaptation(.popover)
                }

                Spacer()

                Text(
                    underTargetCount > 0
                        ? "\(underTargetCount) under target"
                        : "All on target"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(underTargetCount > 0 ? CubbyTheme.warning : CubbyTheme.accentEmphasis)
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(store.coverageRadar, id: \.studentId) { item in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.prefillForStudent(item.mentionLabel) }
                        } label: {
                            HStack(spacing: 8) {
                                StudentAvatarView(
                                    name: item.shortName,
                                    colorToken: item.avatarColor,
                                    localImagePath: item.avatarLocalPath,
                                    size: 26
                                )

                                Text(item.shortName)
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(.primary)
                                    .lineLimit(1)

                                Text("\(item.observationCount)/\(item.target)")
                                    .font(.caption.weight(.semibold))
                                    .monospacedDigit()
                                    .foregroundStyle(
                                        item.belowTarget ? CubbyTheme.warning : CubbyTheme.accentEmphasis
                                    )
                            }
                            .padding(.leading, 8)
                            .padding(.trailing, 12)
                            .frame(minHeight: 44)
                            .background(
                                Capsule()
                                    .fill(CubbyTheme.secondaryGroupedBackground)
                            )
                            .overlay(
                                Capsule()
                                    .strokeBorder(
                                        item.belowTarget
                                            ? CubbyTheme.warning.opacity(0.4)
                                            : CubbyTheme.separator.opacity(0.6),
                                        lineWidth: 1
                                    )
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(
                            "\(item.shortName), \(item.observationCount) of \(item.target) observations"
                        )
                        .accessibilityHint("Prefills this student in the composer")
                        .accessibilityIdentifier("cubby.class.radarChip.\(item.studentId)")
                    }
                }
                .padding(.vertical, 2)
            }
        }
        .accessibilityIdentifier("cubby.class.coverageRadar")
    }

    // MARK: - 2. Compact High-Contrast Unsorted Notes Banner

    private var unsortedBanner: some View {
        let count = store.unsortedBadgeCount
        return Button {
            CubbyTheme.triggerSelectionHaptic()
            isUnsortedSheetPresented = true
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "tray.full.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(CubbyTheme.warning)

                Text(count == 1 ? "1 Unsorted Note waiting" : "\(count) Unsorted Notes waiting")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)

                Spacer()

                Text("Review")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbyTheme.warning)

                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbyTheme.warning)
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(CubbyTheme.warningTint)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(CubbyTheme.warning.opacity(0.35), lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("cubby.class.unsortedBanner")
    }

    // MARK: - 3. Fast One-Handed Quick-Capture Composer

    private var quickCaptureComposerCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            if store.isUnsortedMode {
                HStack(spacing: 8) {
                    Label("Unsorted Mode · saves to queue", systemImage: "tray.and.arrow.down.fill")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.warning)
                    Spacer()
                    Button("Exit") {
                        CubbyTheme.triggerSelectionHaptic()
                        store.isUnsortedMode = false
                    }
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbyTheme.warning)
                    .frame(minWidth: 44, minHeight: 32)
                    .contentShape(Rectangle())
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(CubbyTheme.warningTint)
                )
            }

            TextField(
                store.isUnsortedMode
                    ? "Dictate or jot a raw Unsorted Note…"
                    : "Log an Observation… (@Student #domain)",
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

            Divider()

            HStack(alignment: .center, spacing: 8) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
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
                                tint: CubbyTheme.accentEmphasis
                            ) {
                                store.isMilestone.toggle()
                            }
                            composerTogglePill(
                                title: "Star",
                                systemImage: "star.fill",
                                isActive: store.isStarred,
                                tint: CubbyTheme.warning
                            ) {
                                store.isStarred.toggle()
                            }
                        }

                        composerTogglePill(
                            title: "Unsorted",
                            systemImage: "tray.and.arrow.down.fill",
                            isActive: store.isUnsortedMode,
                            tint: CubbyTheme.warning
                        ) {
                            store.isUnsortedMode.toggle()
                        }
                        .accessibilityIdentifier("cubby.class.unsortedToggle")
                    }
                }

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
                    .padding(.horizontal, 16)
                    .frame(minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(store.isUnsortedMode ? CubbyTheme.warning : CubbyTheme.emerald)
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
                    store.isUnsortedMode ? CubbyTheme.warning.opacity(0.45) : CubbyTheme.separator.opacity(0.5),
                    lineWidth: 1
                )
        )
    }

    private func captureConfirmationBanner(message: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "checkmark.circle.fill")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(CubbyTheme.accentEmphasis)
            Text(message)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.primary)
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(CubbyTheme.emerald.opacity(0.12))
        )
        .transition(reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity))
        .accessibilityIdentifier("cubby.class.captureConfirmation")
    }

    private func disambiguationBanner(mentions: [MobileAmbiguousMention]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(mentions.enumerated()), id: \.offset) { _, mention in
                VStack(alignment: .leading, spacing: 6) {
                    Label("Which Student is \(mention.rawToken)?", systemImage: "questionmark.circle.fill")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.warning)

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
                                        .padding(.horizontal, 12)
                                        .frame(minHeight: 36)
                                        .background(Capsule().fill(CubbyTheme.warningTint))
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
                .fill(CubbyTheme.warningTint)
        )
    }

    private func unmatchedMentionBanner(mentions: [MobileUnmatchedMention]) -> some View {
        let tokens = mentions.map(\.rawToken).joined(separator: ", ")
        let firstToken = mentions.first?.rawToken
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(CubbyTheme.warning)
                Text("Unknown mention \(tokens)")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.primary)
            }

            NotesFlowLayout(horizontalSpacing: 8, verticalSpacing: 6) {
                if let firstToken, !store.students.isEmpty {
                    Menu {
                        ForEach(store.students, id: \.id) { student in
                            Button(student.fullName) {
                                CubbyTheme.triggerSelectionHaptic()
                                Task { await store.replaceUnmatchedMention(firstToken, with: student) }
                            }
                        }
                    } label: {
                        Label("Pick Student", systemImage: "person.crop.circle.badge.checkmark")
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 10)
                            .frame(minHeight: 32)
                            .background(Capsule().fill(CubbyTheme.secondaryGroupedBackground))
                            .foregroundStyle(CubbyTheme.accentEmphasis)
                    }
                }

                if let firstToken {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        Task { await store.stripTriggerFromToken(firstToken) }
                    } label: {
                        Text("Keep as Text")
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 10)
                            .frame(minHeight: 32)
                            .background(Capsule().fill(CubbyTheme.secondaryGroupedBackground))
                            .foregroundStyle(.primary)
                    }
                    .buttonStyle(.plain)
                }

                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    store.isUnsortedMode = true
                } label: {
                    Text("Use Unsorted")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 10)
                        .frame(minHeight: 32)
                        .background(Capsule().fill(CubbyTheme.secondaryGroupedBackground))
                        .foregroundStyle(CubbyTheme.warning)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(CubbyTheme.warningTint)
        )
    }

    private func parsedAttributionPreview(parse: MobileQuickCaptureParseResult) -> some View {
        var seenStudentIds = Set<String>()
        let uniqueMentions = parse.matchedMentions.filter { seenStudentIds.insert($0.studentId).inserted }
        var seenDomains = Set<String>()
        let uniqueDomains = parse.domainNames.filter { seenDomains.insert($0.lowercased()).inserted }
        let unmatchedLower = Set(parse.unmatchedDomainNames.map { $0.lowercased() })

        return NotesFlowLayout(horizontalSpacing: 6, verticalSpacing: 6) {
            ForEach(uniqueMentions, id: \.studentId) { match in
                Text("@\(match.readableName)")
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(CubbyTheme.emerald.opacity(0.15)))
                    .foregroundStyle(CubbyTheme.accentEmphasis)
            }
            ForEach(uniqueDomains, id: \.self) { domainName in
                let isUnmatched = unmatchedLower.contains(domainName.lowercased())
                if isUnmatched {
                    Menu {
                        if !store.domains.isEmpty {
                            Menu("Replace with Learning Domain") {
                                ForEach(store.domains, id: \.id) { domain in
                                    Button("#\(domain.name)") {
                                        CubbyTheme.triggerSelectionHaptic()
                                        Task {
                                            await store.removeUnmatchedDomainTag(domainName)
                                            await store.insertDomainChip(domain)
                                        }
                                    }
                                }
                            }
                        }
                        Button("Remove #\(domainName)", role: .destructive) {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.removeUnmatchedDomainTag(domainName) }
                        }
                    } label: {
                        Label("#\(domainName) (not in domains)", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(Capsule().fill(CubbyTheme.warningTint))
                            .overlay(
                                Capsule()
                                    .strokeBorder(CubbyTheme.warning.opacity(0.45), lineWidth: 1)
                            )
                            .foregroundStyle(CubbyTheme.warning)
                    }
                    .accessibilityLabel("Unmatched Learning Domain \(domainName), tap to fix or remove")
                    .accessibilityIdentifier("cubby.class.unmatchedDomain.\(domainName)")
                } else {
                    Text("#\(domainName)")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(Color.secondary.opacity(0.14)))
                        .foregroundStyle(.secondary)
                }
            }
        }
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
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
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
                    // Surface #Learning Domains first (not in Coverage Radar), then @Students.
                    ForEach(store.domains, id: \.id) { domain in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.insertDomainChip(domain) }
                        } label: {
                            Text("#\(domain.name)")
                                .font(.caption.weight(.medium))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(
                                    Capsule()
                                        .fill(CubbyTheme.color(for: domain.color).opacity(0.14))
                                )
                                .foregroundStyle(CubbyTheme.color(for: domain.color))
                        }
                        .buttonStyle(.plain)
                    }

                    let orderedStudents = orderedQuickInsertStudents
                    ForEach(orderedStudents, id: \.id) { student in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.insertStudentChip(student) }
                        } label: {
                            Text("@\(student.shortName)")
                                .font(.caption.weight(.medium))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(Capsule().fill(CubbyTheme.emerald.opacity(0.12)))
                                .foregroundStyle(CubbyTheme.accentEmphasis)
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
                .font(.caption.weight(.semibold))
                .lineLimit(1)
                .padding(.horizontal, 10)
                .frame(minHeight: 34)
                .background(
                    Capsule()
                        .fill(isActive ? tint.opacity(0.18) : Color.secondary.opacity(0.10))
                )
                .overlay(
                    Capsule()
                        .strokeBorder(isActive ? tint.opacity(0.45) : Color.clear, lineWidth: 1)
                )
                .foregroundStyle(isActive ? tint : .secondary)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(isActive ? .isSelected : [])
    }

    private func submitCapture() async {
        let wasUnsorted = store.isUnsortedMode
        do {
            let outcome = try await store.submitQuickCapture()
            CubbyTheme.triggerSuccessHaptic()
            let confirmationText: String
            switch outcome {
            case .createdObservation:
                confirmationText = "Observation logged to Daily Log"
            case .createdUnsortedNote:
                confirmationText = "Saved to Unsorted Notes"
            }
            showConfirmation(confirmationText)
        } catch {
            captureErrorMessage = friendlyClassNotesError(
                error,
                fallback: wasUnsorted
                    ? "Couldn’t save this Unsorted Note. Please try again."
                    : "Couldn’t save this Observation. Please try again."
            )
        }
    }

    private func showConfirmation(_ message: String) {
        confirmationDismissTask?.cancel()
        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) {
            captureConfirmationMessage = message
        }
        #if canImport(UIKit)
        UIAccessibility.post(notification: .announcement, argument: message)
        #endif
        confirmationDismissTask = Task {
            try? await Task.sleep(nanoseconds: 2_500_000_000)
            guard !Task.isCancelled else { return }
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) {
                captureConfirmationMessage = nil
            }
        }
    }

    private func toggleStarFromFeed(_ observation: MobileObservation) async {
        do {
            _ = try await store.toggleObservationStarred(observation)
            CubbyTheme.triggerSelectionHaptic()
        } catch {
            captureErrorMessage = friendlyClassNotesError(
                error,
                fallback: "Couldn’t update this Observation. Please try again."
            )
        }
    }

    private func deleteObservationFromFeed(_ observation: MobileObservation) async {
        do {
            try await store.deleteObservation(id: observation.id)
            CubbyTheme.triggerLightImpactHaptic()
            showConfirmation("Observation deleted")
        } catch {
            captureErrorMessage = friendlyClassNotesError(
                error,
                fallback: "Couldn’t delete this Observation. Please try again."
            )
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
                Text("No Observations yet")
                    .font(.subheadline.weight(.semibold))
                Text(
                    store.students.isEmpty
                        ? "Jot a Whole Class or Unsorted Note above, or add Students in Roster to enable Coverage Radar."
                        : "Tap a Student in Coverage Radar or type @Student above to log an Observation."
                )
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
                        ObservationRowCard(
                            observation: obs,
                            onTap: { editingObservation = obs },
                            onToggleStar: {
                                Task { await toggleStarFromFeed(obs) }
                            },
                            onDelete: {
                                observationPendingDelete = obs
                            }
                        )
                    }
                }
            }
        }
    }
}
