import CubbyClient
import Foundation
import Observation
import os

/// One day-grouped section inside the iPhone **Daily Log** feed (`Class → Notes`).
public nonisolated struct ObservationDaySection: Identifiable, Equatable, Sendable {
    public var id: String { isoDate }
    public let isoDate: String
    public let title: String
    public let observations: [MobileObservation]

    public init(isoDate: String, title: String, observations: [MobileObservation]) {
        self.isoDate = isoDate
        self.title = title
        self.observations = observations
    }
}

/// Filter pills inside **Student Detail** (`All | Quotes | Milestones`).
public nonisolated enum StudentObservationFilter: String, CaseIterable, Identifiable, Hashable, Sendable {
    case all
    case quotes
    case milestones

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .all: "All"
        case .quotes: "Quotes"
        case .milestones: "Milestones"
        }
    }

    public func filter(_ observations: [MobileObservation]) -> [MobileObservation] {
        switch self {
        case .all:
            return observations
        case .quotes:
            return observations.filter(\.isQuote)
        case .milestones:
            return observations.filter(\.isMilestone)
        }
    }
}

/// `@Observable` `@MainActor` store powering Tab 2 (**Class**: `Notes` & `Roster`) via `CubbyClient`
/// (`ADR-0016`, Phase 2 Ticket 07).
///
/// Handles silent single-Class resolution (no Class name in headers), open-window **Coverage Radar**
/// ordering, Rust-backed `@Student`/`#domain` quick capture with inline disambiguation and 1-tap
/// **Unsorted** capture, atomic **Unsorted Notes** promote/dismiss, and **Student Detail** timelines.
@Observable
public final class ClassStore {
    public private(set) var notesView: ClassNotesView?
    public private(set) var selectedClassId: String?
    public private(set) var isLoading = false
    public private(set) var errorMessage: String?

    // Quick-capture composer state
    public var draftText: String = ""
    public var isUnsortedMode: Bool = false
    public var isQuote: Bool = false
    public var isMilestone: Bool = false
    public var isStarred: Bool = false
    public private(set) var parseResult: MobileQuickCaptureParseResult?
    public private(set) var autocompleteState: MobileAutocompleteState?
    public private(set) var isSubmittingCapture = false
    public private(set) var pendingComposerFocus = false
    public private(set) var refreshRevision: UInt64 = 0

    public var onVaultDidMutate: (@MainActor () -> Void)?
    /// Clean hook point for Ticket 08's `✨ Triage with Gemini` handoff from the Unsorted Notes sheet.
    public var onRequestTriageWithGemini: (@MainActor ([MobileUnsortedNote]) -> Void)?
    /// Hook point for `Refresh with Gemini` inside the Class Pulse editor sheet (`ADR-0021`).
    public var onRequestRefreshClassPulseWithGemini: (@MainActor (MobileClassPulse?, String?) -> Void)?

    public private(set) var availableThemes: [MobileTheme] = []

    private var client: CubbyClient
    private let defaultTodayOverride: String?
    private var loadGeneration: UInt64 = 0
    private var parseGeneration: UInt64 = 0
    private var parseTask: Task<Void, Never>?

    public init(
        client: CubbyClient,
        todayOverride: String? = nil,
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.defaultTodayOverride = todayOverride
        self.onVaultDidMutate = onVaultDidMutate
    }

    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
        parseTask?.cancel()
        parseTask = nil
        loadGeneration &+= 1
        parseGeneration &+= 1
        notesView = nil
        selectedClassId = nil
        parseResult = nil
        autocompleteState = nil
        draftText = ""
        isUnsortedMode = false
        isQuote = false
        isMilestone = false
        isStarred = false
        pendingComposerFocus = false
        errorMessage = nil
    }

    // MARK: - Derived Read Models

    public var activeClasses: [MobileClassSummary] {
        notesView?.activeClasses ?? []
    }

    public var selectedClass: MobileClassSummary? {
        notesView?.selectedClass
    }

    public var hasNoClasses: Bool {
        notesView != nil && activeClasses.isEmpty
    }

    public var hasMultipleActiveClasses: Bool {
        activeClasses.count > 1
    }

    public var effectiveTodayISO: String {
        notesView?.today ?? defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var coverageRadar: [MobileCoverageRadarItem] {
        notesView?.coverageRadar ?? []
    }

    public var unsortedNotes: [MobileUnsortedNote] {
        notesView?.unsortedNotes ?? []
    }

    public var unsortedBadgeCount: Int {
        Int(notesView?.unsortedCount ?? 0)
    }

    public var observations: [MobileObservation] {
        notesView?.observations ?? []
    }

    public var students: [MobileStudentSummary] {
        notesView?.students ?? []
    }

    public var domains: [MobileLearningDomain] {
        notesView?.domains ?? []
    }

    public var classPulse: MobileClassPulse? {
        notesView?.classPulse
    }

    public var hasBlockingAmbiguities: Bool {
        !isUnsortedMode && !(parseResult?.ambiguousMentions.isEmpty ?? true)
    }

    public var hasUnmatchedMentions: Bool {
        !isUnsortedMode && !(parseResult?.unmatchedMentions.isEmpty ?? true)
    }

    public var canSubmitCapture: Bool {
        !draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !isSubmittingCapture
            && !hasBlockingAmbiguities
            && !hasUnmatchedMentions
            && selectedClass != nil
    }

    /// Day-grouped **Daily Log** feed sorted newest-date first.
    public var dayGroupedObservations: [ObservationDaySection] {
        let today = effectiveTodayISO
        let yesterday = CubbyISODate.shiftDays(today, by: -1)

        var grouped: [String: [MobileObservation]] = [:]
        var orderedDates: [String] = []
        for obs in observations {
            let key = obs.observedDate
            if grouped[key] == nil {
                orderedDates.append(key)
            }
            grouped[key, default: []].append(obs)
        }

        return orderedDates.map { iso in
            let title: String
            if iso == today {
                title = "Today"
            } else if iso == yesterday {
                title = "Yesterday"
            } else if let parsed = CubbyISODate.parse(iso) {
                let weekday = CubbyISODate.isoWeekday(year: parsed.year, month: parsed.month, day: parsed.day)
                let shortDay = CubbyISODate.shortWeekdayLabel(for: UInt8(weekday))
                title = "\(shortDay), \(CubbyISODate.readableDateLabel(from: iso))"
            } else {
                title = iso
            }
            return ObservationDaySection(
                isoDate: iso,
                title: title,
                observations: grouped[iso] ?? []
            )
        }
    }

    // MARK: - Loading & Silent Class Resolution

    public func load() async {
        await loadClassNotes(requestedClassId: selectedClassId, showLoading: notesView == nil)
    }

    public func refresh() async {
        await loadClassNotes(requestedClassId: selectedClassId, showLoading: false)
    }

    public func selectClass(id: String) async {
        guard id != selectedClassId else { return }
        selectedClassId = id
        parseTask?.cancel()
        parseTask = nil
        parseGeneration &+= 1
        parseResult = nil
        autocompleteState = nil
        await loadClassNotes(requestedClassId: id, showLoading: true)
        guard selectedClassId == id else { return }
        if !draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            await updateDraftText(draftText)
        }
    }

    private func loadClassNotes(requestedClassId: String?, showLoading: Bool) async {
        loadGeneration &+= 1
        let generation = loadGeneration
        if showLoading {
            isLoading = true
        }
        errorMessage = nil

        do {
            let view = try await client.classNotes(
                classId: requestedClassId,
                todayOverride: defaultTodayOverride
            )
            guard generation == loadGeneration else { return }
            notesView = view
            selectedClassId = view.selectedClass?.id
            refreshRevision &+= 1
            isLoading = false
        } catch {
            guard generation == loadGeneration else { return }
            isLoading = false
            errorMessage = error.localizedDescription
            CubbyLog.ui.error(
                "ClassStore failed loading Class notes: \(error.localizedDescription, privacy: .private)"
            )
        }
    }

    // MARK: - Minimal First-Run Class Creation

    public func createInitialClass(
        name: String,
        academicYear: String? = nil,
        coverageRadarTarget: UInt32? = nil,
        initialStudentNames: [String] = []
    ) async throws {
        let created = try await client.createClass(
            CreateMobileClassInput(
                name: name,
                academicYear: academicYear,
                coverageRadarTarget: coverageRadarTarget,
                initialStudentNames: initialStudentNames
            )
        )
        selectedClassId = created.id
        await refresh()
        onVaultDidMutate?()
    }

    // MARK: - Quick Capture Parser, Autocomplete & Disambiguation

    /// Requests composer focus when `Class → Notes` appears or is already visible.
    public func requestComposerFocus() {
        pendingComposerFocus = true
    }

    /// Consumes a pending composer focus request once handled by the view.
    @discardableResult
    public func consumePendingComposerFocus() -> Bool {
        guard pendingComposerFocus else { return false }
        pendingComposerFocus = false
        return true
    }

    /// Prefills quick capture with `@Name ` (formatted via Rust) and signals the composer to focus.
    public func prefillForStudent(_ mentionLabel: String) async {
        let token = CubbyClient.formatQuickCaptureToken(kind: .student, label: mentionLabel)
        let prefix = "\(token) "
        let nextText: String
        if draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            nextText = prefix
        } else if !draftText.localizedCaseInsensitiveContains(token) {
            nextText = prefix + draftText
        } else {
            nextText = draftText
        }
        isUnsortedMode = false
        pendingComposerFocus = true
        await updateDraftText(nextText)
    }

    /// Synchronously updates `draftText` (preserving SwiftUI cursor & IME composition state) and
    /// schedules a single cancellable background parse + autocomplete query.
    public func setDraftText(_ newText: String, cursorUTF8Byte: Int? = nil) {
        draftText = newText
        parseTask?.cancel()
        parseTask = nil
        parseGeneration &+= 1
        let generation = parseGeneration

        guard let classId = selectedClass?.id else {
            parseResult = nil
            autocompleteState = nil
            return
        }

        if newText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            parseResult = nil
            autocompleteState = nil
            return
        }

        let utf8Count = newText.utf8.count
        let cursor = UInt32(max(0, min(cursorUTF8Byte ?? utf8Count, utf8Count)))

        parseTask = Task { [weak self] in
            guard let self else { return }
            await self.runParse(
                classId: classId,
                text: newText,
                cursor: cursor,
                generation: generation
            )
        }
    }

    public func updateDraftText(_ newText: String, cursorUTF8Byte: Int? = nil) async {
        setDraftText(newText, cursorUTF8Byte: cursorUTF8Byte)
        await parseTask?.value
    }

    private func runParse(
        classId: String,
        text: String,
        cursor: UInt32,
        generation: UInt64
    ) async {
        do {
            async let parsed = client.parseQuickCapture(classId: classId, rawText: text)
            async let autocomplete = client.quickCaptureAutocomplete(
                classId: classId,
                text: text,
                cursorByte: cursor
            )
            let (resolvedParse, resolvedAutocomplete) = try await (parsed, autocomplete)
            guard !Task.isCancelled, generation == parseGeneration, selectedClass?.id == classId else {
                return
            }
            parseResult = resolvedParse
            autocompleteState = resolvedAutocomplete
        } catch is CancellationError {
            return
        } catch {
            guard !Task.isCancelled, generation == parseGeneration else { return }
            CubbyLog.ui.error(
                "Quick capture parse failed: \(error.localizedDescription, privacy: .private)"
            )
        }
    }

    public func applyAutocompleteSuggestion(_ suggestion: MobileAutocompleteSuggestion) async {
        guard let trigger = autocompleteState?.trigger else { return }
        let insertion = CubbyClient.applyQuickCaptureCompletion(
            text: draftText,
            trigger: trigger,
            completionValue: suggestion.completionValue
        )
        await updateDraftText(insertion.text, cursorUTF8Byte: Int(insertion.cursorByte))
    }

    public func insertStudentChip(_ student: MobileStudentSummary) async {
        if let trigger = autocompleteState?.trigger, trigger.kind == .student {
            let insertion = CubbyClient.applyQuickCaptureCompletion(
                text: draftText,
                trigger: trigger,
                completionValue: student.mentionLabel
            )
            await updateDraftText(insertion.text, cursorUTF8Byte: Int(insertion.cursorByte))
            return
        }
        let token = CubbyClient.formatQuickCaptureToken(kind: .student, label: student.mentionLabel)
        let appended = appendToken(token, to: draftText)
        await updateDraftText(appended)
    }

    public func insertDomainChip(_ domain: MobileLearningDomain) async {
        if let trigger = autocompleteState?.trigger, trigger.kind == .domain {
            let insertion = CubbyClient.applyQuickCaptureCompletion(
                text: draftText,
                trigger: trigger,
                completionValue: domain.name
            )
            await updateDraftText(insertion.text, cursorUTF8Byte: Int(insertion.cursorByte))
            return
        }
        let token = CubbyClient.formatQuickCaptureToken(kind: .domain, label: domain.name)
        let appended = appendToken(token, to: draftText)
        await updateDraftText(appended)
    }

    public func resolveAmbiguousMention(
        _ mention: MobileAmbiguousMention,
        candidate: MobileAmbiguousStudentCandidate
    ) async {
        let updated: String
        if !candidate.resolvedText.isEmpty, parseResult?.rawText == draftText {
            updated = candidate.resolvedText
        } else {
            updated = CubbyClient.resolveAmbiguousMention(
                in: draftText,
                rawToken: mention.rawToken,
                studentShortName: candidate.fullName
            )
        }
        await updateDraftText(updated)
    }

    /// Replaces an unmatched `@token` in `draftText` with a chosen student's formatted `@Student` token.
    public func replaceUnmatchedMention(
        _ rawToken: String,
        with student: MobileStudentSummary
    ) async {
        let replacement = CubbyClient.formatQuickCaptureToken(kind: .student, label: student.mentionLabel)
        let updated = draftText.replacingOccurrences(of: rawToken, with: replacement)
        await updateDraftText(updated)
    }

    /// Strips the leading `@` or `#` trigger from an unmatched token so it becomes plain text.
    public func stripTriggerFromToken(_ rawToken: String) async {
        guard rawToken.hasPrefix("@") || rawToken.hasPrefix("#") else { return }
        let plain = String(rawToken.dropFirst())
        let updated = draftText.replacingOccurrences(of: rawToken, with: plain)
        await updateDraftText(updated)
    }

    /// Removes an unmatched `#domain` tag cleanly from `draftText` so it isn't silently dropped on save.
    public func removeUnmatchedDomainTag(_ domainName: String) async {
        let escaped = NSRegularExpression.escapedPattern(for: domainName)
        let pattern = "(?i)(?:^|\\s)#(?:\"\(escaped)\"|\(escaped))(?=\\s|$)"
        let updated: String
        if let regex = try? NSRegularExpression(pattern: pattern) {
            let range = NSRange(draftText.startIndex..., in: draftText)
            updated = regex
                .stringByReplacingMatches(in: draftText, range: range, withTemplate: "")
                .replacingOccurrences(of: "  ", with: " ")
                .trimmingCharacters(in: .whitespaces)
        } else {
            updated = draftText
                .replacingOccurrences(of: "#\(domainName)", with: "", options: .caseInsensitive)
                .trimmingCharacters(in: .whitespaces)
        }
        await updateDraftText(updated)
    }

    @discardableResult
    public func submitQuickCapture() async throws -> MobileQuickCaptureOutcome {
        guard !isSubmittingCapture else {
            throw CubbyFfiError.Validation(message: "A note submission is already in progress.")
        }
        guard let classId = selectedClass?.id else {
            throw CubbyFfiError.Validation(message: "No active Class is selected.")
        }
        isSubmittingCapture = true
        defer { isSubmittingCapture = false }

        let submittedText = draftText
        let outcome = try await client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: classId,
                rawText: submittedText,
                forceUnsorted: isUnsortedMode,
                isQuote: isQuote,
                isMilestone: isMilestone,
                starred: isStarred,
                contextText: nil,
                observedAt: nil
            )
        )

        parseTask?.cancel()
        parseTask = nil
        parseGeneration &+= 1
        draftText = ""
        isUnsortedMode = false
        isQuote = false
        isMilestone = false
        isStarred = false
        parseResult = nil
        autocompleteState = nil

        await refresh()
        onVaultDidMutate?()
        return outcome
    }

    // MARK: - Observation Edit & Delete

    @discardableResult
    public func updateObservation(
        _ input: UpdateMobileObservationInput
    ) async throws -> MobileObservation {
        let updated = try await client.updateObservation(input)
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    public func deleteObservation(id: String) async throws {
        try await client.deleteObservation(observationId: id)
        await refresh()
        onVaultDidMutate?()
    }

    /// Quick-toggles the `starred` flag on an existing **Observation** without altering other fields.
    @discardableResult
    public func toggleObservationStarred(_ observation: MobileObservation) async throws -> MobileObservation {
        try await updateObservation(
            UpdateMobileObservationInput(
                id: observation.id,
                rawText: observation.rawText,
                studentIds: observation.studentIds,
                domainIds: observation.domainIds,
                isQuote: observation.isQuote,
                isMilestone: observation.isMilestone,
                starred: !observation.starred,
                contextText: observation.contextText,
                clearContextText: false,
                observedAt: nil
            )
        )
    }

    // MARK: - Unsorted Notes Triage & Ticket 08 Hook

    public func parseRawTextForActiveClass(_ rawText: String) async throws -> MobileQuickCaptureParseResult {
        guard let classId = selectedClass?.id else {
            throw CubbyFfiError.Validation(message: "No active Class is selected.")
        }
        return try await client.parseQuickCapture(classId: classId, rawText: rawText)
    }

    @discardableResult
    public func promoteUnsortedNote(
        _ input: PromoteMobileUnsortedNoteInput
    ) async throws -> MobileObservation {
        let created = try await client.promoteUnsortedNote(input)
        await refresh()
        onVaultDidMutate?()
        return created
    }

    public func dismissUnsortedNote(id: String) async throws {
        try await client.dismissUnsortedNote(noteId: id)
        await refresh()
        onVaultDidMutate?()
    }

    /// Invokes Ticket 08's Gemini triage handoff hook with the currently waiting **Unsorted Notes**.
    public func requestTriageWithGemini() {
        let notes = unsortedNotes
        guard !notes.isEmpty else { return }
        onRequestTriageWithGemini?(notes)
    }

    // MARK: - Class Pulse (`ADR-0021`)

    public func loadThemesForPulseEditor() async {
        do {
            let library = try await client.library()
            availableThemes = library.themes
        } catch {
            CubbyLog.ui.error(
                "ClassStore failed loading Themes for Class Pulse editor: \(error.localizedDescription, privacy: .private)"
            )
        }
    }

    @discardableResult
    public func saveClassPulse(
        bodyMarkdown: String,
        currentThemeId: String?,
        themeFocusNote: String?
    ) async throws -> MobileClassPulse {
        guard let classId = selectedClass?.id else {
            throw CubbyFfiError.Validation(message: "No active Class is selected.")
        }
        let trimmedFocus = themeFocusNote?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let saved = try await client.upsertClassPulse(
            UpsertMobileClassPulseInput(
                classId: classId,
                bodyMarkdown: bodyMarkdown,
                currentThemeId: currentThemeId,
                clearCurrentTheme: currentThemeId == nil,
                themeFocusNote: trimmedFocus.isEmpty ? nil : trimmedFocus,
                clearThemeFocusNote: trimmedFocus.isEmpty,
                source: .teacher,
                overwriteTeacherEdited: true
            )
        )
        await refresh()
        onVaultDidMutate?()
        return saved
    }

    /// Invokes the Gemini handoff hook to refresh the active Class's **Class Pulse**.
    public func requestRefreshClassPulseWithGemini() {
        onRequestRefreshClassPulseWithGemini?(classPulse, selectedClass?.name)
    }

    // MARK: - Student Detail Timeline

    public func loadStudentTimeline(studentId: String) async throws -> StudentTimelineView {
        try await client.studentTimeline(
            studentId: studentId,
            todayOverride: defaultTodayOverride
        )
    }

    // MARK: - Private Helpers

    private func appendToken(_ token: String, to existing: String) -> String {
        if existing.isEmpty {
            return "\(token) "
        }
        if existing.hasSuffix(" ") || existing.hasSuffix("\n") {
            return "\(existing)\(token) "
        }
        return "\(existing) \(token) "
    }
}
