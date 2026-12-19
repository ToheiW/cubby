import CryptoKit
import CubbyClient
import Foundation

/// Explicit originating Timetable Slot identity passed through Lesson navigation.
///
/// Never inferred by searching for the Lesson or choosing the nearest date.
public nonisolated struct PlanningSlotOrigin: Codable, Equatable, Hashable, Sendable {
    public let weekStartDate: String
    public let weekRowId: String
    public let weekday: UInt8
    public let date: String
    public let dayName: String
    public let startTime: String
    public let endTime: String?
    public let timeOverride: String?
    public let effectiveLabel: String?
    public let freeformNote: String?

    public init(
        weekStartDate: String,
        weekRowId: String,
        weekday: UInt8,
        date: String,
        dayName: String = "",
        startTime: String = "",
        endTime: String? = nil,
        timeOverride: String? = nil,
        effectiveLabel: String? = nil,
        freeformNote: String? = nil
    ) {
        self.weekStartDate = weekStartDate
        self.weekRowId = weekRowId
        self.weekday = weekday
        self.date = date
        self.dayName = dayName
        self.startTime = startTime
        self.endTime = endTime
        self.timeOverride = timeOverride
        self.effectiveLabel = effectiveLabel
        self.freeformNote = freeformNote
    }

    /// Canonical identity key for draft scoping (`weekStartDate:weekRowId:weekday`).
    public var scopeIdentifier: String {
        "\(weekStartDate):\(weekRowId):\(weekday)"
    }

    public var effectiveStartTime: String {
        let trimmedOverride = timeOverride?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !trimmedOverride.isEmpty {
            return trimmedOverride
        }
        return startTime
    }

    public var displayTime: String {
        let trimmedOverride = timeOverride?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !trimmedOverride.isEmpty {
            if trimmedOverride.contains("–") || trimmedOverride.contains("-") {
                return trimmedOverride
            }
            if let end = endTime?.trimmingCharacters(in: .whitespacesAndNewlines), !end.isEmpty {
                return "\(trimmedOverride)–\(end)"
            }
            return trimmedOverride
        }
        if let end = endTime?.trimmingCharacters(in: .whitespacesAndNewlines), !end.isEmpty {
            return startTime.isEmpty ? end : "\(startTime)–\(end)"
        }
        return startTime
    }

    /// Duration in minutes when start/end times are `HH:MM` (24-hour), honoring `timeOverride`.
    public var durationMinutes: Int? {
        if let trimmedOverride = timeOverride?.trimmingCharacters(in: .whitespacesAndNewlines),
            !trimmedOverride.isEmpty
        {
            let rangeParts = trimmedOverride.split(whereSeparator: { $0 == "–" || $0 == "-" })
            if rangeParts.count == 2,
                let s = Self.parseMinutes(String(rangeParts[0])),
                let e = Self.parseMinutes(String(rangeParts[1])),
                e > s
            {
                return e - s
            }
        }
        guard let startMinutes = Self.parseMinutes(effectiveStartTime),
            let endTime,
            let endMinutes = Self.parseMinutes(endTime),
            endMinutes > startMinutes
        else {
            return nil
        }
        return endMinutes - startMinutes
    }

    private static func parseMinutes(_ raw: String) -> Int? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(separator: ":")
        guard parts.count == 2,
            let hours = Int(parts[0]),
            let minutes = Int(parts[1]),
            (0..<24).contains(hours),
            (0..<60).contains(minutes)
        else {
            return nil
        }
        return hours * 60 + minutes
    }
}

/// Scope key isolating first-message drafts per `(local Vault, Lesson?, Week?, Slot?)`.
public nonisolated enum PlanningDraftScope: Codable, Equatable, Hashable, Sendable {
    case general
    case lesson(lessonId: String, slot: PlanningSlotOrigin?)

    public static func == (lhs: PlanningDraftScope, rhs: PlanningDraftScope) -> Bool {
        lhs.storageKey == rhs.storageKey
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(storageKey)
    }

    /// Stable string key used to persist scoped drafts in `gemini_drafts`.
    public var storageKey: String {
        switch self {
        case .general:
            return "general"
        case .lesson(let lessonId, let slot):
            if let slot {
                return "lesson:\(lessonId):slot:\(slot.scopeIdentifier)"
            }
            return "lesson:\(lessonId):unscheduled"
        }
    }

    public var lessonId: String? {
        switch self {
        case .general: return nil
        case .lesson(let lessonId, _): return lessonId
        }
    }

    public var slotOrigin: PlanningSlotOrigin? {
        switch self {
        case .general: return nil
        case .lesson(_, let slot): return slot
        }
    }
}

/// Editable shortcut prompts shown in the composer.
///
/// Tapping a shortcut populates the editable composer and waits for explicit Send.
public nonisolated enum PlanningShortcut: String, CaseIterable, Identifiable, Codable, Equatable, Hashable, Sendable {
    case worksheet
    case flashcards
    case differentiate
    case fiveMinuteActivity
    case homework
    case backupActivity

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .worksheet: "Worksheet"
        case .flashcards: "Flashcards"
        case .differentiate: "Differentiate"
        case .fiveMinuteActivity: "Five-minute activity"
        case .homework: "Homework"
        case .backupActivity: "Backup activity"
        }
    }

    public var systemImage: String {
        switch self {
        case .worksheet: "doc.text"
        case .flashcards: "rectangle.on.rectangle"
        case .differentiate: "slider.horizontal.3"
        case .fiveMinuteActivity: "timer"
        case .homework: "house"
        case .backupActivity: "sparkles"
        }
    }

    /// True when the shortcut defaults to a printable A4 PDF (`Worksheet`, `Flashcards`, `Homework`).
    public var defaultsToA4PDF: Bool {
        switch self {
        case .worksheet, .flashcards, .homework:
            return true
        case .differentiate, .fiveMinuteActivity, .backupActivity:
            return false
        }
    }

    /// Editable starter prompt placed in the composer without auto-sending.
    public var defaultPrompt: String {
        switch self {
        case .worksheet:
            return "Create a printable A4 worksheet for this lesson."
        case .flashcards:
            return "Create printable A4 flashcards with cutting guides for this lesson."
        case .differentiate:
            return "Suggest ways to differentiate this lesson for different readiness levels in a readable reply."
        case .fiveMinuteActivity:
            return "Suggest a five-minute activity for this lesson in a quick readable reply."
        case .homework:
            return "Create a printable A4 homework sheet for families based on this lesson."
        case .backupActivity:
            return "Suggest a low-prep backup activity for this lesson in a readable reply."
        }
    }

    /// Output format guidance appended to system instructions unless the teacher specifies another format.
    var formatGuidance: String {
        switch self {
        case .worksheet:
            return "Default output for Worksheet: printable A4 PDF (unless the teacher asks for a different format)."
        case .flashcards:
            return "Default output for Flashcards: printable A4 PDF with clear cutting guides (unless the teacher asks for a different format)."
        case .differentiate:
            return "Default output for Differentiate: concise, readable formatted chat reply (unless the teacher explicitly asks for a PDF)."
        case .fiveMinuteActivity:
            return "Default output for Five-minute activity: concise, readable formatted chat reply (unless the teacher explicitly asks for a PDF)."
        case .homework:
            return "Default output for Homework: printable A4 PDF (unless the teacher asks for a different format)."
        case .backupActivity:
            return "Default output for Backup activity: concise, readable formatted chat reply (unless the teacher explicitly asks for a PDF)."
        }
    }
}

/// Linked Asset metadata included in Planning Context (selectable for initial file-content inclusion).
public nonisolated struct PlanningAssetItem: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let description: String
    public let tags: [String]
    public let kind: String
    public let mimeType: String
    public let filename: String?
    public let localFilePath: String?
    public let isMissing: Bool
    public let groupId: String?
    public let supportsInlineContent: Bool

    public init(
        id: String,
        title: String,
        description: String,
        tags: [String],
        kind: String,
        mimeType: String,
        filename: String?,
        localFilePath: String?,
        isMissing: Bool,
        groupId: String?,
        supportsInlineContent: Bool
    ) {
        self.id = id
        self.title = title
        self.description = description
        self.tags = tags
        self.kind = kind
        self.mimeType = mimeType
        self.filename = filename
        self.localFilePath = localFilePath
        self.isMissing = isMissing
        self.groupId = groupId
        self.supportsInlineContent = supportsInlineContent
    }

    init(summary: MobileAssetSummary, groupId: String? = nil) {
        let resolvedKind = Self.kindLabel(summary.kind)
        let canInline = !summary.isMissing
            && summary.localFilePath != nil
            && Self.supportsInline(kind: summary.kind, mimeType: summary.mimeType)
        self.init(
            id: summary.id,
            title: summary.title,
            description: summary.notesMarkdown.trimmingCharacters(in: .whitespacesAndNewlines),
            tags: summary.tags.map(\.name),
            kind: resolvedKind,
            mimeType: summary.mimeType,
            filename: summary.filename,
            localFilePath: summary.localFilePath,
            isMissing: summary.isMissing,
            groupId: groupId ?? summary.groupId,
            supportsInlineContent: canInline
        )
    }

    private static func kindLabel(_ kind: MobileAssetKind) -> String {
        switch kind {
        case .pdf: "PDF"
        case .image: "Image"
        case .office: "Document"
        case .audio: "Audio"
        case .text: "Note"
        case .other: "File"
        }
    }

    private static func supportsInline(kind: MobileAssetKind, mimeType: String) -> Bool {
        switch kind {
        case .pdf, .image, .text, .audio:
            return true
        case .office, .other:
            let lower = mimeType.lowercased()
            return lower.hasPrefix("text/") || lower == "application/pdf" || lower.hasPrefix("image/")
        }
    }
}

/// Asset Group under ADR-0006: preserves group title, group-owned Tags, and individual selectable members.
public nonisolated struct PlanningAssetGroupItem: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let description: String
    public let tags: [String]
    public let members: [PlanningAssetItem]

    public init(
        id: String,
        title: String,
        description: String,
        tags: [String],
        members: [PlanningAssetItem]
    ) {
        self.id = id
        self.title = title
        self.description = description
        self.tags = tags
        self.members = members
    }

    init(summary: MobileAssetGroupSummary) {
        self.init(
            id: summary.id,
            title: summary.title,
            description: summary.notesMarkdown.trimmingCharacters(in: .whitespacesAndNewlines),
            tags: summary.tags.map(\.name),
            members: summary.assets.map { PlanningAssetItem(summary: $0, groupId: summary.id) }
        )
    }
}

/// Concise Lesson Reflection summary bundled in `PlanningContextSnapshot` (`ADR-0021`).
public nonisolated struct PlanningLessonReflectionSummary: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let taughtOn: String
    public let relativeAge: String
    public let className: String?
    public let cohortRelation: String
    public let signals: [String]
    public let notes: String

    public init(
        id: String,
        taughtOn: String,
        relativeAge: String,
        className: String?,
        cohortRelation: String,
        signals: [String],
        notes: String
    ) {
        self.id = id
        self.taughtOn = taughtOn
        self.relativeAge = relativeAge
        self.className = className
        self.cohortRelation = cohortRelation
        self.signals = signals
        self.notes = notes
    }

    public init(reflection: MobileLessonReflection) {
        self.init(
            id: reflection.id,
            taughtOn: reflection.taughtOn,
            relativeAge: reflection.relativeAge,
            className: reflection.className,
            cohortRelation: Self.cohortLabel(reflection.cohortRelation),
            signals: reflection.signals.map(Self.signalLabel),
            notes: reflection.notes.trimmingCharacters(in: .whitespacesAndNewlines)
        )
    }

    public var cohortBadge: String {
        switch cohortRelation {
        case "active_class":
            if let className, !className.isEmpty { return "\(className) (current)" }
            return "Current Class"
        case "other_active_class":
            if let className, !className.isEmpty { return "\(className) (other active Class)" }
            return "Other active Class"
        case "archived_class":
            if let className, !className.isEmpty { return "\(className) (archived)" }
            return "Archived Class"
        default:
            return "Unlinked"
        }
    }

    private static func signalLabel(_ signal: MobileLessonReflectionSignal) -> String {
        switch signal {
        case .workedWell: "Worked well"
        case .tooLong: "Too long"
        case .tooHard: "Too hard"
        case .tooEasy: "Too easy"
        case .needsTweak: "Needs tweak"
        }
    }

    private static func cohortLabel(_ relation: MobileReflectionCohortRelation) -> String {
        switch relation {
        case .activeClass: "active_class"
        case .otherActiveClass: "other_active_class"
        case .archivedClass: "archived_class"
        case .unlinked: "unlinked"
        }
    }
}

/// Concise active-Class Pulse snapshot attached via the ON-by-default toggle pill (`ADR-0021`).
public nonisolated struct PlanningClassPulseSnapshot: Codable, Equatable, Hashable, Sendable {
    public static let staleThresholdDays: Int64 = 21

    public let classId: String
    public let className: String?
    public let activeThemeId: String?
    public let activeThemeName: String?
    public let themeFocusNote: String?
    public let bodyMarkdown: String
    public let ageDays: Int64
    public let isStale: Bool
    public let teacherEdited: Bool

    public init(
        classId: String,
        className: String? = nil,
        activeThemeId: String? = nil,
        activeThemeName: String? = nil,
        themeFocusNote: String? = nil,
        bodyMarkdown: String = "",
        ageDays: Int64 = 0,
        isStale: Bool = false,
        teacherEdited: Bool = false
    ) {
        self.classId = classId
        self.className = className
        self.activeThemeId = activeThemeId
        self.activeThemeName = activeThemeName
        self.themeFocusNote = themeFocusNote
        self.bodyMarkdown = bodyMarkdown
        self.ageDays = ageDays
        self.isStale = isStale
        self.teacherEdited = teacherEdited
    }

    public var isEmpty: Bool {
        bodyMarkdown.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && (activeThemeName?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
            && (themeFocusNote?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
    }

    public var ageLabel: String {
        if ageDays <= 0 { return "Updated today" }
        if ageDays == 1 { return "Updated 1 day ago" }
        return "Updated \(ageDays) days ago"
    }

    public static func from(
        pulse: MobileClassPulse?,
        className: String?
    ) -> PlanningClassPulseSnapshot? {
        guard let pulse else { return nil }
        let snapshot = PlanningClassPulseSnapshot(
            classId: pulse.classId,
            className: className,
            activeThemeId: pulse.currentThemeId,
            activeThemeName: pulse.activeTheme?.name,
            themeFocusNote: pulse.themeFocusNote,
            bodyMarkdown: pulse.bodyMarkdown,
            ageDays: pulse.ageDays,
            isStale: pulse.isStale,
            teacherEdited: pulse.teacherEdited
        )
        return snapshot.isEmpty ? nil : snapshot
    }

    /// Formats the Class Pulse block with explicit soft-hint framing (`ADR-0021`).
    public func formattedPromptContext() -> String {
        var lines: [String] = []
        lines.append("[Class Pulse — Soft Planning Hints]")
        lines.append("Treat the Class Pulse and Active Theme below as lightweight, evolving soft hints — never rigid constraints or bans. Keep newly drafted reusable Lessons class-wide and free of individual Student names unless explicitly asked. Raw recent Observations and Lesson Reflections are pull-only via get_planning_insights.")
        if let className, !className.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lines.append("Active Class: \(className)")
        }
        if let theme = activeThemeName?.trimmingCharacters(in: .whitespacesAndNewlines), !theme.isEmpty {
            lines.append("Pinned Active Theme: \(theme)")
        }
        if let focus = themeFocusNote?.trimmingCharacters(in: .whitespacesAndNewlines), !focus.isEmpty {
            lines.append("Theme Focus: \(focus)")
        }
        var freshLine = ageLabel
        if isStale {
            freshLine += " (may be stale — 21+ days old)"
        }
        lines.append(freshLine)
        let body = bodyMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
        if !body.isEmpty {
            lines.append(body)
        }
        return lines.joined(separator: "\n")
    }
}

/// Assembled local Planning Context snapshot used for the composer card, drift detection, and
/// exact persisted sent-context history.
public nonisolated struct PlanningContextSnapshot: Codable, Equatable, Hashable, Sendable {
    public let vaultId: String
    public let lessonId: String
    public let lessonTitle: String
    public let aimsMarkdown: String
    public let themeIds: [String]
    public let themeNames: [String]
    public let lessonTags: [String]
    public let requiredProps: [String]
    public let slot: PlanningSlotOrigin?
    public let standaloneAssets: [PlanningAssetItem]
    public let assetGroups: [PlanningAssetGroupItem]
    public let selectedAssetIds: Set<String>
    public let lessonRecentReflections: [PlanningLessonReflectionSummary]
    public let lessonTotalReflectionCount: Int
    public let capturedAt: Date

    public init(
        vaultId: String,
        lessonId: String,
        lessonTitle: String,
        aimsMarkdown: String,
        themeIds: [String],
        themeNames: [String],
        lessonTags: [String],
        requiredProps: [String],
        slot: PlanningSlotOrigin?,
        standaloneAssets: [PlanningAssetItem],
        assetGroups: [PlanningAssetGroupItem],
        selectedAssetIds: Set<String> = [],
        lessonRecentReflections: [PlanningLessonReflectionSummary] = [],
        lessonTotalReflectionCount: Int = 0,
        capturedAt: Date = Date()
    ) {
        self.vaultId = vaultId
        self.lessonId = lessonId
        self.lessonTitle = lessonTitle
        self.aimsMarkdown = aimsMarkdown
        self.themeIds = themeIds
        self.themeNames = themeNames
        self.lessonTags = lessonTags
        self.requiredProps = requiredProps
        self.slot = slot
        self.standaloneAssets = standaloneAssets
        self.assetGroups = assetGroups
        self.selectedAssetIds = selectedAssetIds
        self.lessonRecentReflections = lessonRecentReflections
        self.lessonTotalReflectionCount = lessonTotalReflectionCount
        self.capturedAt = capturedAt
    }

    private enum CodingKeys: String, CodingKey {
        case vaultId, lessonId, lessonTitle, aimsMarkdown, themeIds, themeNames, lessonTags
        case requiredProps, slot, standaloneAssets, assetGroups, selectedAssetIds
        case lessonRecentReflections, lessonTotalReflectionCount, capturedAt
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        vaultId = try container.decode(String.self, forKey: .vaultId)
        lessonId = try container.decode(String.self, forKey: .lessonId)
        lessonTitle = try container.decode(String.self, forKey: .lessonTitle)
        aimsMarkdown = try container.decode(String.self, forKey: .aimsMarkdown)
        themeIds = try container.decode([String].self, forKey: .themeIds)
        themeNames = try container.decode([String].self, forKey: .themeNames)
        lessonTags = try container.decode([String].self, forKey: .lessonTags)
        requiredProps = try container.decode([String].self, forKey: .requiredProps)
        slot = try container.decodeIfPresent(PlanningSlotOrigin.self, forKey: .slot)
        standaloneAssets = try container.decode([PlanningAssetItem].self, forKey: .standaloneAssets)
        assetGroups = try container.decode([PlanningAssetGroupItem].self, forKey: .assetGroups)
        selectedAssetIds = try container.decodeIfPresent(Set<String>.self, forKey: .selectedAssetIds) ?? []
        lessonRecentReflections = try container.decodeIfPresent(
            [PlanningLessonReflectionSummary].self,
            forKey: .lessonRecentReflections
        ) ?? []
        lessonTotalReflectionCount = try container.decodeIfPresent(
            Int.self,
            forKey: .lessonTotalReflectionCount
        ) ?? lessonRecentReflections.count
        capturedAt = try container.decode(Date.self, forKey: .capturedAt)
    }

    public var allAssets: [PlanningAssetItem] {
        standaloneAssets + assetGroups.flatMap(\.members)
    }

    public func withSelectedAssetIds(_ ids: Set<String>) -> PlanningContextSnapshot {
        PlanningContextSnapshot(
            vaultId: vaultId,
            lessonId: lessonId,
            lessonTitle: lessonTitle,
            aimsMarkdown: aimsMarkdown,
            themeIds: themeIds,
            themeNames: themeNames,
            lessonTags: lessonTags,
            requiredProps: requiredProps,
            slot: slot,
            standaloneAssets: standaloneAssets,
            assetGroups: assetGroups,
            selectedAssetIds: ids,
            lessonRecentReflections: lessonRecentReflections,
            lessonTotalReflectionCount: lessonTotalReflectionCount,
            capturedAt: capturedAt
        )
    }

    /// Deterministic fingerprint of local Vault content (ignoring `capturedAt` and `selectedAssetIds`)
    /// so we can detect whether the Lesson or Slot changed locally since the draft started.
    public var contentFingerprint: String {
        struct FingerprintPayload: Encodable {
            let lessonId: String
            let lessonTitle: String
            let aimsMarkdown: String
            let themeIds: [String]
            let themeNames: [String]
            let lessonTags: [String]
            let requiredProps: [String]
            let slot: PlanningSlotOrigin?
            let standaloneAssets: [PlanningAssetItem]
            let assetGroups: [PlanningAssetGroupItem]
            let lessonRecentReflections: [PlanningLessonReflectionSummary]
            let lessonTotalReflectionCount: Int
        }
        let payload = FingerprintPayload(
            lessonId: lessonId,
            lessonTitle: lessonTitle,
            aimsMarkdown: aimsMarkdown,
            themeIds: themeIds,
            themeNames: themeNames,
            lessonTags: lessonTags,
            requiredProps: requiredProps,
            slot: slot,
            standaloneAssets: standaloneAssets,
            assetGroups: assetGroups,
            lessonRecentReflections: lessonRecentReflections,
            lessonTotalReflectionCount: lessonTotalReflectionCount
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let data = (try? encoder.encode(payload)) ?? Data()
        let digest = SHA256.hash(data: data)
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    /// Formats the structured Planning Context block sent to Gemini with the first message.
    public func formattedPromptContext() -> String {
        var lines: [String] = []
        lines.append("[Planning Context — Lesson]")
        lines.append("Lesson ID: \(lessonId)")
        lines.append("Title: \(lessonTitle)")
        if !themeNames.isEmpty {
            lines.append("Themes: \(themeNames.joined(separator: ", "))")
        }
        if !lessonTags.isEmpty {
            lines.append("Lesson Tags: \(lessonTags.joined(separator: ", "))")
        }
        let trimmedAims = aimsMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedAims.isEmpty {
            lines.append("Aims, Instructions & Notes:")
            lines.append(trimmedAims)
        }
        if !requiredProps.isEmpty {
            lines.append("Required Props (requirements to prepare — do not assume these are already on hand):")
            for prop in requiredProps {
                lines.append("- \(prop)")
            }
        }
        if let slot {
            lines.append("")
            lines.append("[Originating Timetable Slot]")
            var dateLine = "Date: \(slot.date)"
            if !slot.dayName.isEmpty {
                dateLine += " (\(slot.dayName))"
            }
            lines.append(dateLine)
            if !slot.displayTime.isEmpty {
                var timeLine = "Time: \(slot.displayTime)"
                if let duration = slot.durationMinutes {
                    timeLine += " (\(duration) minutes)"
                }
                lines.append(timeLine)
            }
            if let label = slot.effectiveLabel?.trimmingCharacters(in: .whitespacesAndNewlines), !label.isEmpty {
                lines.append("Slot Label: \(label)")
            }
            if let note = slot.freeformNote?.trimmingCharacters(in: .whitespacesAndNewlines), !note.isEmpty {
                lines.append("Slot Notes: \(note)")
            }
        }
        if !standaloneAssets.isEmpty || !assetGroups.isEmpty {
            lines.append("")
            lines.append("[Linked Resources]")
            for asset in standaloneAssets {
                lines.append(formatAssetLine(asset, indent: "- "))
            }
            for group in assetGroups {
                var header = "- Asset Group: \(group.title) (group_id: \(group.id))"
                if !group.tags.isEmpty {
                    header += " | Group Tags: \(group.tags.joined(separator: ", "))"
                }
                if !group.description.isEmpty {
                    header += " | Notes: \(group.description)"
                }
                lines.append(header)
                for member in group.members {
                    lines.append(formatAssetLine(member, indent: "  - "))
                }
            }
            let selectedNames = allAssets
                .filter { selectedAssetIds.contains($0.id) }
                .map(\.title)
            if !selectedNames.isEmpty {
                lines.append("Attached file contents included with this message: \(selectedNames.joined(separator: ", "))")
            } else {
                lines.append("No linked file contents attached initially. Use inspect_item on demand if you need to read a linked Asset.")
            }
        }
        if !lessonRecentReflections.isEmpty {
            lines.append("")
            let countNote = lessonTotalReflectionCount > lessonRecentReflections.count
                ? " (showing latest \(lessonRecentReflections.count) of \(lessonTotalReflectionCount))"
                : ""
            lines.append("[Recent Lesson Reflections — Soft Hints\(countNote)]")
            lines.append("Treat these dated reflections as lightweight soft hints (toddlers shift weekly and single off-days happen), never rigid bans:")
            for reflection in lessonRecentReflections {
                var header = "- \(reflection.taughtOn) (\(reflection.relativeAge)) · \(reflection.cohortBadge)"
                if !reflection.signals.isEmpty {
                    header += " | Signals: \(reflection.signals.joined(separator: ", "))"
                }
                lines.append(header)
                if !reflection.notes.isEmpty {
                    lines.append("  Notes: \(reflection.notes)")
                }
            }
        }
        return lines.joined(separator: "\n")
    }

    private func formatAssetLine(_ asset: PlanningAssetItem, indent: String) -> String {
        var parts: [String] = ["\(asset.title) (id: \(asset.id), type: \(asset.kind))"]
        if !asset.tags.isEmpty {
            parts.append("tags: \(asset.tags.joined(separator: ", "))")
        }
        if !asset.description.isEmpty {
            parts.append("notes: \(asset.description)")
        }
        if asset.isMissing {
            parts.append("file missing on device")
        } else if selectedAssetIds.contains(asset.id) {
            parts.append("file content attached")
        }
        return indent + parts.joined(separator: " | ")
    }
}

/// Persisted first-message draft state scoped to `(vaultId, PlanningDraftScope)`.
public nonisolated struct PlanningDraftState: Codable, Equatable, Hashable, Sendable {
    public var scope: PlanningDraftScope
    public var text: String
    public var audienceRawValue: String
    public var selectedAssetIds: Set<String>
    public var isContextRemoved: Bool
    public var includeClassPulse: Bool
    public var activeShortcut: PlanningShortcut?
    public var lastSnapshotFingerprint: String?
    public var updatedAt: Date

    public init(
        scope: PlanningDraftScope,
        text: String = "",
        audienceRawValue: String = "auto",
        selectedAssetIds: Set<String> = [],
        isContextRemoved: Bool = false,
        includeClassPulse: Bool = true,
        activeShortcut: PlanningShortcut? = nil,
        lastSnapshotFingerprint: String? = nil,
        updatedAt: Date = Date()
    ) {
        self.scope = scope
        self.text = text
        self.audienceRawValue = audienceRawValue
        self.selectedAssetIds = selectedAssetIds
        self.isContextRemoved = isContextRemoved
        self.includeClassPulse = includeClassPulse
        self.activeShortcut = activeShortcut
        self.lastSnapshotFingerprint = lastSnapshotFingerprint
        self.updatedAt = updatedAt
    }

    private enum CodingKeys: String, CodingKey {
        case scope, text, audienceRawValue, selectedAssetIds, isContextRemoved
        case includeClassPulse, activeShortcut, lastSnapshotFingerprint, updatedAt
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        scope = try container.decode(PlanningDraftScope.self, forKey: .scope)
        text = try container.decode(String.self, forKey: .text)
        audienceRawValue = try container.decodeIfPresent(String.self, forKey: .audienceRawValue) ?? "auto"
        selectedAssetIds = try container.decodeIfPresent(Set<String>.self, forKey: .selectedAssetIds) ?? []
        isContextRemoved = try container.decodeIfPresent(Bool.self, forKey: .isContextRemoved) ?? false
        includeClassPulse = try container.decodeIfPresent(Bool.self, forKey: .includeClassPulse) ?? true
        activeShortcut = try container.decodeIfPresent(PlanningShortcut.self, forKey: .activeShortcut)
        lastSnapshotFingerprint = try container.decodeIfPresent(String.self, forKey: .lastSnapshotFingerprint)
        updatedAt = try container.decodeIfPresent(Date.self, forKey: .updatedAt) ?? Date()
    }

    public var isMeaningfullyEmpty: Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && audienceRawValue == GeminiAudience.auto.rawValue
            && selectedAssetIds.isEmpty
            && !isContextRemoved
            && includeClassPulse
            && activeShortcut == nil
    }
}

/// Result of assembling or refreshing Planning Context from the local Vault (zero network traffic).
public nonisolated struct PlanningContextAssemblyResult: Equatable, Sendable {
    public let snapshot: PlanningContextSnapshot?
    public let validSelectedAssetIds: Set<String>
    public let didUpdateSinceDraft: Bool
    public let unavailableNotice: String?
}

/// Pure local assembler reading `LessonDetailView` and explicitly supplied `PlanningSlotOrigin`
/// from `CubbyClient` with zero network traffic and zero Slot inference.
public nonisolated enum PlanningContextAssembler: Sendable {
    public static let updatedDraftNotice = "Lesson updated since you started this draft"

    public static func assemble(
        client: CubbyClient,
        vaultId: String,
        lessonId: String,
        slotOrigin: PlanningSlotOrigin?,
        selectedAssetIds: Set<String>,
        previousFingerprint: String?,
        activeClassId: String? = nil
    ) async -> PlanningContextAssemblyResult {
        var unavailableReasons: [String] = []

        let detail: LessonDetailView
        do {
            detail = try await client.lessonDetail(lessonId: lessonId)
        } catch {
            return PlanningContextAssemblyResult(
                snapshot: nil,
                validSelectedAssetIds: [],
                didUpdateSinceDraft: false,
                unavailableNotice: "This Lesson is no longer available in your local Vault, so its context cannot be included. Your draft has been preserved."
            )
        }

        // Resolve explicitly supplied Slot ONLY — never infer a Slot!
        var resolvedSlot: PlanningSlotOrigin? = nil
        if let slotOrigin {
            do {
                let week = try await client.timetableWeek(weekDate: slotOrigin.weekStartDate)
                if let row = week.rows.first(where: { $0.id == slotOrigin.weekRowId }),
                    let slot = row.slots.first(where: { $0.weekday == slotOrigin.weekday })
                {
                    let lessonStillInSlot = slot.items.contains(where: {
                        $0.itemKind == .lesson && $0.targetId == lessonId
                    })
                    if lessonStillInSlot {
                        let day = week.days.first(where: { $0.weekday == slotOrigin.weekday })
                        resolvedSlot = PlanningSlotOrigin(
                            weekStartDate: week.weekStartDate,
                            weekRowId: row.id,
                            weekday: slot.weekday,
                            date: day?.date ?? slotOrigin.date,
                            dayName: day?.dayName ?? slotOrigin.dayName,
                            startTime: row.startTime,
                            endTime: row.endTime,
                            timeOverride: slot.timeOverride,
                            effectiveLabel: slot.effectiveLabel ?? row.defaultLabel,
                            freeformNote: slot.freeformNote
                        )
                    } else {
                        unavailableReasons.append(
                            "The originating Timetable Slot (\(slotOrigin.date) \(slotOrigin.displayTime)) no longer contains this Lesson and will not be included."
                        )
                    }
                } else {
                    unavailableReasons.append(
                        "The originating Timetable Slot (\(slotOrigin.date)) is no longer available and will not be included."
                    )
                }
            } catch {
                unavailableReasons.append(
                    "The originating Timetable Slot could not be loaded locally and will not be included."
                )
            }
        }

        let standaloneAssets = detail.assets
            .filter { $0.groupId == nil }
            .map { PlanningAssetItem(summary: $0, groupId: nil) }
        let assetGroups = detail.assetGroups.map { PlanningAssetGroupItem(summary: $0) }
        let allAssets = standaloneAssets + assetGroups.flatMap(\.members)
        let assetsById = Dictionary(uniqueKeysWithValues: allAssets.map { ($0.id, $0) })

        var validSelected: Set<String> = []
        var missingSelectedTitles: [String] = []
        for id in selectedAssetIds {
            if let asset = assetsById[id] {
                if asset.isMissing || asset.localFilePath == nil {
                    missingSelectedTitles.append(asset.title)
                } else {
                    validSelected.insert(id)
                }
            } else {
                missingSelectedTitles.append("a removed file")
            }
        }
        if !missingSelectedTitles.isEmpty {
            let names = missingSelectedTitles.joined(separator: ", ")
            unavailableReasons.append(
                "Selected file unavailable and cannot be included: \(names)."
            )
        }

        let recentReflectionsResult = try? await client.lessonRecentReflections(
            lessonId: lessonId,
            activeClassId: activeClassId,
            limit: 2
        )
        let recentReflections = (recentReflectionsResult?.recentReflections ?? [])
            .map(PlanningLessonReflectionSummary.init(reflection:))
        let totalReflectionCount = Int(recentReflectionsResult?.totalReflectionCount ?? Int64(recentReflections.count))

        let snapshot = PlanningContextSnapshot(
            vaultId: vaultId,
            lessonId: detail.summary.id,
            lessonTitle: detail.summary.title,
            aimsMarkdown: detail.summary.aimsMarkdown,
            themeIds: detail.themes.map(\.id),
            themeNames: detail.themes.map(\.name),
            lessonTags: detail.summary.tags.map(\.name),
            requiredProps: detail.props.sorted(by: { $0.sortOrder < $1.sortOrder }).map(\.label),
            slot: resolvedSlot,
            standaloneAssets: standaloneAssets,
            assetGroups: assetGroups,
            selectedAssetIds: validSelected,
            lessonRecentReflections: recentReflections,
            lessonTotalReflectionCount: totalReflectionCount,
            capturedAt: Date()
        )

        let didUpdate: Bool
        if let previousFingerprint, !previousFingerprint.isEmpty {
            didUpdate = snapshot.contentFingerprint != previousFingerprint
        } else {
            didUpdate = false
        }

        let notice = unavailableReasons.isEmpty ? nil : unavailableReasons.joined(separator: " ")
        return PlanningContextAssemblyResult(
            snapshot: snapshot,
            validSelectedAssetIds: validSelected,
            didUpdateSinceDraft: didUpdate,
            unavailableNotice: notice
        )
    }

    /// Loads selected file bytes off-MainActor for initial message attachment.
    public static func loadSelectedFileAttachments(
        from snapshot: PlanningContextSnapshot
    ) async -> (attachments: [GeminiAttachment], missingTitles: [String]) {
        let selected = snapshot.allAssets.filter { snapshot.selectedAssetIds.contains($0.id) }
        guard !selected.isEmpty else { return ([], []) }

        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                var loaded: [GeminiAttachment] = []
                var missing: [String] = []
                for item in selected {
                    guard !item.isMissing,
                        let path = item.localFilePath,
                        let data = try? Data(contentsOf: URL(fileURLWithPath: path))
                    else {
                        missing.append(item.title)
                        continue
                    }
                    let mime = item.mimeType.isEmpty ? "application/octet-stream" : item.mimeType
                    loaded.append(GeminiAttachment(mimeType: mime, data: data))
                }
                continuation.resume(returning: (loaded, missing))
            }
        }
    }
}
