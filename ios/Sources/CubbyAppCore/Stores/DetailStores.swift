import CubbyClient
import CubbyGemini
import Foundation
import Observation
import os

/// Explicit section ordering for **Lesson Detail** (`ADR-0016`, Ticket 10):
/// **Props** and linked 1-tap **Assets** always render at the top above editable aims/notes so
/// classroom materials are reachable immediately without scrolling past paragraphs.
public nonisolated enum LessonDetailSection: Equatable, Hashable, Sendable {
    case props
    case assets
    case notes
    case reflections
}

/// Explicit originating Timetable Week & Slot context passed when opening a **Lesson** from
/// **Timetable**. Never inferred when opening a **Lesson** from **Library**, **Asset Detail**,
/// or search results.
public nonisolated struct LessonSlotContext: Codable, Equatable, Hashable, Sendable {
    public let weekStartDate: String
    public let date: String
    public let weekday: UInt8
    public let dayName: String
    public let weekRowId: String
    public let startTime: String
    public let endTime: String?
    public let timeOverride: String?
    public let displayTime: String
    public let label: String?
    public let notes: String?

    public init(
        weekStartDate: String,
        date: String,
        weekday: UInt8,
        dayName: String,
        weekRowId: String,
        startTime: String,
        endTime: String? = nil,
        timeOverride: String? = nil,
        displayTime: String,
        label: String? = nil,
        notes: String? = nil
    ) {
        self.weekStartDate = weekStartDate
        self.date = date
        self.weekday = weekday
        self.dayName = dayName
        self.weekRowId = weekRowId
        self.startTime = startTime
        self.endTime = endTime
        self.timeOverride = timeOverride
        self.displayTime = displayTime
        self.label = label
        self.notes = notes
    }

    public init(today: TodayView, slot: MobileTodaySlot) {
        let computedDisplayTime: String
        if let override = slot.timeOverride?.trimmingCharacters(in: .whitespacesAndNewlines),
           !override.isEmpty
        {
            computedDisplayTime = override
        } else if let end = slot.endTime?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !end.isEmpty
        {
            computedDisplayTime = "\(slot.startTime)–\(end)"
        } else {
            computedDisplayTime = slot.startTime
        }
        self.init(
            weekStartDate: today.weekStartDate,
            date: today.date,
            weekday: today.weekday,
            dayName: today.dayName,
            weekRowId: slot.weekRowId,
            startTime: slot.startTime,
            endTime: slot.endTime,
            timeOverride: slot.timeOverride,
            displayTime: computedDisplayTime,
            label: slot.effectiveLabel,
            notes: slot.freeformNote
        )
    }

    /// Computed duration in minutes when start/end times are `HH:MM`, honoring `timeOverride`.
    public var durationMinutes: Int? {
        asPlanningSlotOrigin.durationMinutes
    }

    /// Converts this explicit Timetable Slot context into `CubbyGemini`'s `PlanningSlotOrigin`.
    public var asPlanningSlotOrigin: PlanningSlotOrigin {
        PlanningSlotOrigin(
            weekStartDate: weekStartDate,
            weekRowId: weekRowId,
            weekday: weekday,
            date: date,
            dayName: dayName,
            startTime: startTime,
            endTime: endTime,
            timeOverride: timeOverride,
            effectiveLabel: label,
            freeformNote: notes
        )
    }
}

/// Identifies a **Lesson** presentation along with its optional originating Timetable **Slot**.
public nonisolated struct PresentedLessonTarget: Identifiable, Equatable, Hashable, Sendable {
    public let lessonId: String
    public let slotContext: LessonSlotContext?

    public var id: String {
        if let slotContext {
            return "\(lessonId)::\(slotContext.weekStartDate)::\(slotContext.date)::\(slotContext.weekRowId)"
        }
        return lessonId
    }

    public init(lessonId: String, slotContext: LessonSlotContext? = nil) {
        self.lessonId = lessonId
        self.slotContext = slotContext
    }
}

/// `@Observable` `@MainActor` store for **Lesson Detail** (`LessonDetailView`).
@Observable
public final class LessonDetailStore {
    public static let sectionOrder: [LessonDetailSection] = [.props, .assets, .notes, .reflections]

    public let lessonId: String
    public let slotContext: LessonSlotContext?
    public let activeClassId: String?
    public private(set) var detail: MobileLessonDetail?
    public private(set) var reflections: [MobileLessonReflection] = []
    public private(set) var isLoading = false
    public private(set) var isSaving = false
    public private(set) var isLoadingReflections = false
    public private(set) var reflectionError: String?
    public private(set) var errorMessage: String?
    public private(set) var saveConfirmationMessage: String?

    public var draftTitle = ""
    public var draftAimsMarkdown = ""

    public var onVaultDidMutate: (@MainActor () -> Void)?

    private let client: CubbyClient

    public init(
        lessonId: String,
        slotContext: LessonSlotContext? = nil,
        activeClassId: String? = nil,
        client: CubbyClient,
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.lessonId = lessonId
        self.slotContext = slotContext
        self.activeClassId = activeClassId
        self.client = client
        self.onVaultDidMutate = onVaultDidMutate
    }

    public var hasUnsavedChanges: Bool {
        guard let detail else { return false }
        return draftTitle != detail.summary.title || draftAimsMarkdown != detail.summary.aimsMarkdown
    }

    public var allLinkedAssets: [MobileAssetSummary] {
        guard let detail else { return [] }
        var seen = Set<String>()
        var combined: [MobileAssetSummary] = []
        for asset in detail.assets where seen.insert(asset.id).inserted {
            combined.append(asset)
        }
        for group in detail.assetGroups {
            for asset in group.assets where seen.insert(asset.id).inserted {
                combined.append(asset)
            }
        }
        return combined
    }

    public func load() async {
        isLoading = true
        errorMessage = nil
        do {
            let loaded = try await client.lessonDetail(lessonId: lessonId)
            detail = loaded
            draftTitle = loaded.summary.title
            draftAimsMarkdown = loaded.summary.aimsMarkdown
            await loadReflections()
            isLoading = false
        } catch {
            CubbyLog.ui.error(
                "LessonDetailStore failed loading lessonId=\(self.lessonId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    // MARK: - Lesson Reflections (`ADR-0021`)

    public func loadReflections(activeClassId overrideClassId: String? = nil) async {
        isLoadingReflections = true
        reflectionError = nil
        defer { isLoadingReflections = false }
        let resolvedClassId = overrideClassId ?? activeClassId
        do {
            let recent = try await client.lessonRecentReflections(
                lessonId: lessonId,
                activeClassId: resolvedClassId,
                limit: 50
            )
            reflections = recent.recentReflections
        } catch {
            CubbyLog.ui.error(
                "LessonDetailStore failed loading reflections lessonId=\(self.lessonId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            reflectionError = error.localizedDescription
        }
    }

    @discardableResult
    public func createReflection(
        classId: String?,
        taughtOn: String?,
        signals: [MobileLessonReflectionSignal],
        notes: String?
    ) async throws -> MobileLessonReflection {
        reflectionError = nil
        let trimmedNotes = notes?.trimmingCharacters(in: .whitespacesAndNewlines)
        let created = try await client.createLessonReflection(
            CreateMobileLessonReflectionInput(
                lessonId: lessonId,
                classId: classId,
                taughtOn: taughtOn,
                signals: signals,
                notes: (trimmedNotes?.isEmpty == false) ? trimmedNotes : nil
            )
        )
        await refreshAfterReflectionMutation()
        return created
    }

    @discardableResult
    public func updateReflection(
        id: String,
        classId: String?,
        clearClassId: Bool,
        taughtOn: String?,
        signals: [MobileLessonReflectionSignal]?,
        notes: String?
    ) async throws -> MobileLessonReflection {
        reflectionError = nil
        let updated = try await client.updateLessonReflection(
            UpdateMobileLessonReflectionInput(
                id: id,
                classId: classId,
                clearClassId: clearClassId,
                taughtOn: taughtOn,
                signals: signals,
                notes: notes
            )
        )
        await refreshAfterReflectionMutation()
        return updated
    }

    public func deleteReflection(id: String) async throws {
        reflectionError = nil
        try await client.deleteLessonReflection(reflectionId: id)
        await refreshAfterReflectionMutation()
    }

    private func refreshAfterReflectionMutation() async {
        await loadReflections()
        if let updatedDetail = try? await client.lessonDetail(lessonId: lessonId) {
            detail = updatedDetail
        }
        onVaultDidMutate?()
    }

    public func discardEdits() {
        guard let detail else { return }
        draftTitle = detail.summary.title
        draftAimsMarkdown = detail.summary.aimsMarkdown
        errorMessage = nil
        saveConfirmationMessage = nil
    }

    public func saveEdits() async throws {
        let trimmedTitle = draftTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedTitle.isEmpty else {
            throw CubbyFfiError.Validation(message: "Lesson title cannot be empty.")
        }
        isSaving = true
        errorMessage = nil
        saveConfirmationMessage = nil
        defer { isSaving = false }

        do {
            let updated = try await client.updateLesson(
                lessonId: lessonId,
                title: trimmedTitle,
                aimsMarkdown: draftAimsMarkdown
            )
            detail = updated
            draftTitle = updated.summary.title
            draftAimsMarkdown = updated.summary.aimsMarkdown
            saveConfirmationMessage = "Saved"
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "LessonDetailStore failed saving lessonId=\(self.lessonId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            throw error
        }
    }
}

/// `@Observable` `@MainActor` store for **Asset Detail** (`AssetDetailView`).
@Observable
public final class AssetDetailStore {
    public let assetId: String
    public private(set) var detail: MobileAssetDetail?
    public private(set) var isLoading = false
    public private(set) var isSaving = false
    public private(set) var isReplacingFile = false
    public private(set) var errorMessage: String?
    public private(set) var saveConfirmationMessage: String?
    public private(set) var replaceFeedbackMessage: String?

    public var draftTitle = ""
    public var draftNotesMarkdown = ""

    public var onVaultDidMutate: (@MainActor () -> Void)?
    public var onAssetFileReplaced: (@MainActor (_ previousPath: String?, _ newPath: String?) async -> Void)?

    private let client: CubbyClient

    public init(
        assetId: String,
        client: CubbyClient,
        onVaultDidMutate: (@MainActor () -> Void)? = nil,
        onAssetFileReplaced: (@MainActor (_ previousPath: String?, _ newPath: String?) async -> Void)? = nil
    ) {
        self.assetId = assetId
        self.client = client
        self.onVaultDidMutate = onVaultDidMutate
        self.onAssetFileReplaced = onAssetFileReplaced
    }

    public var hasUnsavedChanges: Bool {
        guard let detail else { return false }
        return draftTitle != detail.asset.title || draftNotesMarkdown != detail.asset.notesMarkdown
    }

    public func load() async {
        isLoading = true
        errorMessage = nil
        do {
            let loaded = try await client.assetDetail(assetId: assetId)
            detail = loaded
            draftTitle = loaded.asset.title
            draftNotesMarkdown = loaded.asset.notesMarkdown
            isLoading = false
        } catch {
            CubbyLog.ui.error(
                "AssetDetailStore failed loading assetId=\(self.assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    public func saveEdits() async throws {
        let trimmedTitle = draftTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedTitle.isEmpty else {
            throw CubbyFfiError.Validation(message: "Asset title cannot be empty.")
        }
        isSaving = true
        errorMessage = nil
        saveConfirmationMessage = nil
        defer { isSaving = false }

        do {
            let updated = try await client.updateAsset(
                assetId: assetId,
                title: trimmedTitle,
                notesMarkdown: draftNotesMarkdown
            )
            detail = updated
            draftTitle = updated.asset.title
            draftNotesMarkdown = updated.asset.notesMarkdown
            saveConfirmationMessage = "Saved"
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "AssetDetailStore failed saving assetId=\(self.assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            throw error
        }
    }

    public func setAlreadyMade(_ alreadyMade: Bool) async {
        do {
            let updated = try await client.setAssetAlreadyMade(
                assetId: assetId,
                alreadyMade: alreadyMade
            )
            detail = updated
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "AssetDetailStore failed toggling Already Made assetId=\(self.assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
        }
    }

    public func inspectReplacement(
        source: AssetReplacementSource
    ) async throws -> AssetReplacementPreflight {
        try await client.inspectAssetReplacement(assetId: assetId, source: source)
    }

    @discardableResult
    public func replaceFile(
        source: AssetReplacementSource,
        resetPrepProgress: Bool = true
    ) async throws -> ReplaceAssetFileResult {
        let previousPath = detail?.asset.localFilePath
        let hadUnsavedEdits = hasUnsavedChanges
        isReplacingFile = true
        errorMessage = nil
        replaceFeedbackMessage = nil
        defer { isReplacingFile = false }

        do {
            let result = try await client.replaceAssetFile(
                assetId: assetId,
                source: source,
                resetPrepProgress: resetPrepProgress
            )
            let updated = try await client.assetDetail(assetId: assetId)
            detail = updated
            if !hadUnsavedEdits {
                draftTitle = updated.asset.title
                draftNotesMarkdown = updated.asset.notesMarkdown
            }
            await onAssetFileReplaced?(previousPath, updated.asset.localFilePath)
            onVaultDidMutate?()
            replaceFeedbackMessage = result.unchanged
                ? "File is already up to date"
                : "File replaced"
            return result
        } catch {
            CubbyLog.ui.error(
                "AssetDetailStore failed replacing file assetId=\(self.assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            throw error
        }
    }
}
