@_exported import CubbyShareStaging
import CubbyCoreFFI
import Foundation

// Re-export immutable `Sendable` FFI value types so downstream modules (`CubbyAppCore`, Sync,
// Gemini, Operate UI) consume the single source of truth (`ADR-0004`) without needing direct
// access to raw synchronous UniFFI constructors on `CubbyMobileEngine`.

public typealias AssetDetailView = CubbyCoreFFI.AssetDetailView
public typealias MobileAssetDetail = CubbyCoreFFI.AssetDetailView
public typealias CalendarMonthView = CubbyCoreFFI.CalendarMonthView
public typealias CreateMobileEventInput = CubbyCoreFFI.CreateMobileEventInput
public typealias CreateMobileTodoInput = CubbyCoreFFI.CreateMobileTodoInput
public typealias CubbyFfiError = CubbyCoreFFI.CubbyFfiError
public typealias InboxView = CubbyCoreFFI.InboxView
public typealias LessonDetailView = CubbyCoreFFI.LessonDetailView
public typealias MobileLessonDetail = CubbyCoreFFI.LessonDetailView
public typealias LibraryView = CubbyCoreFFI.LibraryView
public typealias MobileAssetGroupSummary = CubbyCoreFFI.MobileAssetGroupSummary
public typealias MobileAssetKind = CubbyCoreFFI.MobileAssetKind
public typealias MobileAssetSummary = CubbyCoreFFI.MobileAssetSummary
public typealias MobileCalendarDayMarker = CubbyCoreFFI.MobileCalendarDayMarker
public typealias MobileCalendarEvent = CubbyCoreFFI.MobileCalendarEvent
public typealias MobileCalendarTodo = CubbyCoreFFI.MobileCalendarTodo
public typealias MobileDayReadiness = CubbyCoreFFI.MobileDayReadiness
public typealias MobileFileInboxInput = CubbyCoreFFI.MobileFileInboxInput
public typealias MobileInboxItem = CubbyCoreFFI.MobileInboxItem
public typealias MobileLessonSummary = CubbyCoreFFI.MobileLessonSummary
public typealias MobileMorningProp = CubbyCoreFFI.MobileMorningProp
public typealias MobileOversizedInboxWarning = CubbyCoreFFI.MobileOversizedInboxWarning
public typealias MobilePairResult = CubbyCoreFFI.MobilePairResult
public typealias MobilePrepChecklistItem = CubbyCoreFFI.MobilePrepChecklistItem
public typealias MobilePrepChecklistPlacement = CubbyCoreFFI.MobilePrepChecklistPlacement
public typealias MobilePrepStepState = CubbyCoreFFI.MobilePrepStepState
public typealias MobilePropItem = CubbyCoreFFI.MobilePropItem
public typealias MobileSearchAssetGroupHit = CubbyCoreFFI.MobileSearchAssetGroupHit
public typealias MobileSearchAssetHit = CubbyCoreFFI.MobileSearchAssetHit
public typealias MobileSearchCalendarEventHit = CubbyCoreFFI.MobileSearchCalendarEventHit
public typealias MobileSearchInboxHit = CubbyCoreFFI.MobileSearchInboxHit
public typealias MobileSearchLessonHit = CubbyCoreFFI.MobileSearchLessonHit
public typealias MobileSearchTagHit = CubbyCoreFFI.MobileSearchTagHit
public typealias MobileSearchThemeHit = CubbyCoreFFI.MobileSearchThemeHit
public typealias MobileSearchTimetableWeekHit = CubbyCoreFFI.MobileSearchTimetableWeekHit
public typealias MobileSearchTodoHit = CubbyCoreFFI.MobileSearchTodoHit
public typealias MobileSyncPeerInfo = CubbyCoreFFI.MobileSyncPeerInfo
public typealias MobileTag = CubbyCoreFFI.MobileTag
public typealias MobileTheme = CubbyCoreFFI.MobileTheme
public typealias MobileTimetableDay = CubbyCoreFFI.MobileTimetableDay
public typealias MobileTimetableItemKind = CubbyCoreFFI.MobileTimetableItemKind
public typealias MobileTimetablePlacedItem = CubbyCoreFFI.MobileTimetablePlacedItem
public typealias MobileTimetableRow = CubbyCoreFFI.MobileTimetableRow
public typealias MobileTimetableSlot = CubbyCoreFFI.MobileTimetableSlot
public typealias MobileTodaySlot = CubbyCoreFFI.MobileTodaySlot
public typealias PeerSyncConfig = CubbyCoreFFI.PeerSyncConfig
public typealias PrepChecklistView = CubbyCoreFFI.PrepChecklistView
public typealias SaveGeneratedPdfAssetInput = CubbyCoreFFI.SaveGeneratedPdfAssetInput
public typealias SearchView = CubbyCoreFFI.SearchView
public typealias SyncPhase = CubbyCoreFFI.SyncPhase
public typealias SyncProgress = CubbyCoreFFI.SyncProgress
public typealias SyncStatusView = CubbyCoreFFI.SyncStatusView
public typealias SyncSummary = CubbyCoreFFI.SyncSummary
public typealias TimetableWeekView = CubbyCoreFFI.TimetableWeekView
public typealias TodayView = CubbyCoreFFI.TodayView
public typealias UpdateMobileEventInput = CubbyCoreFFI.UpdateMobileEventInput
public typealias UpdateMobileTodoInput = CubbyCoreFFI.UpdateMobileTodoInput

// Direct printing & provisioning FFI value types (`ADR-0017`).
public typealias FfiDirectJobSubmission = CubbyCoreFFI.FfiDirectJobSubmission
public typealias FfiDriverDialect = CubbyCoreFFI.FfiDriverDialect
public typealias FfiOfficePdfCacheEntry = CubbyCoreFFI.FfiOfficePdfCacheEntry
public typealias FfiOfficePdfSyncResult = CubbyCoreFFI.FfiOfficePdfSyncResult
public typealias FfiPrepPrintState = CubbyCoreFFI.FfiPrepPrintState
public typealias FfiPrintBatchItem = CubbyCoreFFI.FfiPrintBatchItem
public typealias FfiPrintBatchSlotContext = CubbyCoreFFI.FfiPrintBatchSlotContext
public typealias FfiPrintBatchTarget = CubbyCoreFFI.FfiPrintBatchTarget
public typealias FfiPrintColorMode = CubbyCoreFFI.FfiPrintColorMode
public typealias FfiPrintDuplexMode = CubbyCoreFFI.FfiPrintDuplexMode
public typealias FfiPrintPaperSize = CubbyCoreFFI.FfiPrintPaperSize
public typealias FfiPrintPaperSource = CubbyCoreFFI.FfiPrintPaperSource
public typealias FfiPrintProfile = CubbyCoreFFI.FfiPrintProfile
public typealias FfiPrintProvisioningPayload = CubbyCoreFFI.FfiPrintProvisioningPayload
public typealias FfiPrintScalingMode = CubbyCoreFFI.FfiPrintScalingMode
public typealias FfiPrintSettings = CubbyCoreFFI.FfiPrintSettings
public typealias FfiPrintSettingsPatch = CubbyCoreFFI.FfiPrintSettingsPatch
public typealias FfiPrinterAuthStatus = CubbyCoreFFI.FfiPrinterAuthStatus
public typealias FfiPrinterMarker = CubbyCoreFFI.FfiPrinterMarker
public typealias FfiPrinterState = CubbyCoreFFI.FfiPrinterState
public typealias FfiPrinterStatus = CubbyCoreFFI.FfiPrinterStatus
public typealias FfiPrinterTray = CubbyCoreFFI.FfiPrinterTray
public typealias FfiProvisionedPrinter = CubbyCoreFFI.FfiProvisionedPrinter
public typealias FfiResolvedPrintBatch = CubbyCoreFFI.FfiResolvedPrintBatch
public typealias FfiSkippedPrintItem = CubbyCoreFFI.FfiSkippedPrintItem
public typealias MobilePrintHostCallback = CubbyCoreFFI.MobilePrintHostCallback

// Lightweight Swift UI & domain-convenience extensions on the single-source-of-truth FFI print
// value types (`ADR-0004`, `ADR-0017`).

extension FfiPrintPaperSize: CaseIterable {
    public static var allCases: [FfiPrintPaperSize] { [.a4, .a3] }

    public var label: String {
        switch self {
        case .a4: "A4"
        case .a3: "A3"
        }
    }

    /// Exact portrait page width in PDF points (ISO 216, `72 pt/in`).
    public var widthPoints: Double {
        switch self {
        case .a4: 595.28
        case .a3: 841.89
        }
    }

    /// Exact portrait page height in PDF points (ISO 216, `72 pt/in`).
    public var heightPoints: Double {
        switch self {
        case .a4: 841.89
        case .a3: 1190.55
        }
    }
}

extension FfiPrintPaperSource: CaseIterable {
    public static var allCases: [FfiPrintPaperSource] { [.auto, .bypassTray] }

    public var label: String {
        switch self {
        case .auto: "Auto"
        case .bypassTray: "Bypass"
        }
    }
}

extension FfiPrintColorMode: CaseIterable {
    public static var allCases: [FfiPrintColorMode] { [.grayscale, .color] }

    public var label: String {
        switch self {
        case .grayscale: "Gray"
        case .color: "Color"
        }
    }
}

extension FfiPrintDuplexMode: CaseIterable {
    public static var allCases: [FfiPrintDuplexMode] {
        [.oneSided, .twoSidedLongEdge, .twoSidedShortEdge]
    }

    /// Compact segmented-control label.
    public var label: String {
        switch self {
        case .oneSided: "1-Sided"
        case .twoSidedLongEdge: "Long"
        case .twoSidedShortEdge: "Short"
        }
    }

    /// Recipe-line label (`Class Worksheet · 20× · A4 · Gray · 2-sided`).
    public var recipeLabel: String {
        switch self {
        case .oneSided: "1-sided"
        case .twoSidedLongEdge: "2-sided"
        case .twoSidedShortEdge: "2-sided short"
        }
    }

    public var isDuplex: Bool { self != .oneSided }
}

extension FfiPrintScalingMode: CaseIterable {
    public static var allCases: [FfiPrintScalingMode] { [.actualSize, .fitToPage] }

    public var label: String {
        switch self {
        case .actualSize: "Actual"
        case .fitToPage: "Fit"
        }
    }
}

extension FfiPrintSettings {
    public static let copiesRange: ClosedRange<Int> = 1 ... 999

    public static let `default` = FfiPrintSettings(
        paperSize: .a4,
        paperSource: .auto,
        copies: 1,
        colorMode: .grayscale,
        duplexMode: .oneSided,
        pageRange: nil,
        scalingMode: .actualSize,
        collate: true
    )

    public init(
        paperSize: FfiPrintPaperSize = .a4,
        paperSource: FfiPrintPaperSource = .auto,
        copies: Int = 1,
        colorMode: FfiPrintColorMode = .grayscale,
        duplexMode: FfiPrintDuplexMode = .oneSided,
        pageRange: String? = nil,
        scalingMode: FfiPrintScalingMode = .actualSize,
        collate: Bool = true
    ) {
        self.init(
            paperSize: paperSize,
            paperSource: paperSource,
            copies: UInt16(clamping: max(0, copies)),
            colorMode: colorMode,
            duplexMode: duplexMode,
            pageRange: pageRange,
            scalingMode: scalingMode,
            collate: collate
        )
    }

    /// Returns a copy with selected fields replaced (pass `.some(nil)` to clear `pageRange`).
    public func updating(
        paperSize: FfiPrintPaperSize? = nil,
        paperSource: FfiPrintPaperSource? = nil,
        copies: Int? = nil,
        colorMode: FfiPrintColorMode? = nil,
        duplexMode: FfiPrintDuplexMode? = nil,
        pageRange: String?? = nil,
        scalingMode: FfiPrintScalingMode? = nil,
        collate: Bool? = nil
    ) -> FfiPrintSettings {
        FfiPrintSettings(
            paperSize: paperSize ?? self.paperSize,
            paperSource: paperSource ?? self.paperSource,
            copies: copies.map { UInt16(clamping: max(0, $0)) } ?? self.copies,
            colorMode: colorMode ?? self.colorMode,
            duplexMode: duplexMode ?? self.duplexMode,
            pageRange: pageRange ?? self.pageRange,
            scalingMode: scalingMode ?? self.scalingMode,
            collate: collate ?? self.collate
        )
    }

    /// Trimmed page range, or `nil` when blank.
    public var normalizedPageRange: String? {
        guard let trimmed = pageRange?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    /// Crisp one-line recipe such as `Class Worksheet · 20× · A4 · Gray · 2-sided`.
    public func recipeSummary(profileName: String? = nil) -> String {
        var parts: [String] = []
        if let profileName, !profileName.isEmpty {
            parts.append(profileName)
        }
        parts.append("\(copies)×")
        parts.append(paperSize.label)
        if paperSource == .bypassTray {
            parts.append("Bypass")
        }
        parts.append(colorMode.label)
        parts.append(duplexMode.recipeLabel)
        if let range = normalizedPageRange {
            parts.append("p. \(range)")
        }
        return parts.joined(separator: " · ")
    }
}

extension FfiPrintSettingsPatch {
    public init(
        paperSize: FfiPrintPaperSize? = nil,
        paperSource: FfiPrintPaperSource? = nil,
        copies: Int? = nil,
        colorMode: FfiPrintColorMode? = nil,
        duplexMode: FfiPrintDuplexMode? = nil,
        pageRange: String? = nil,
        scalingMode: FfiPrintScalingMode? = nil,
        collate: Bool? = nil
    ) {
        let ffiCopies: UInt16? = copies.map { UInt16(clamping: max(1, $0)) }
        self.init(
            paperSize: paperSize,
            paperSource: paperSource,
            copies: ffiCopies,
            colorMode: colorMode,
            duplexMode: duplexMode,
            pageRange: pageRange,
            scalingMode: scalingMode,
            collate: collate
        )
    }

    public var isEmpty: Bool { self == FfiPrintSettingsPatch() }

    /// Patch containing only the fields where `edited` differs from `base`.
    public static func diff(
        from base: FfiPrintSettings,
        to edited: FfiPrintSettings
    ) -> FfiPrintSettingsPatch {
        FfiPrintSettingsPatch(
            paperSize: edited.paperSize != base.paperSize ? edited.paperSize : nil,
            paperSource: edited.paperSource != base.paperSource ? edited.paperSource : nil,
            copies: edited.copies != base.copies ? edited.copies : nil,
            colorMode: edited.colorMode != base.colorMode ? edited.colorMode : nil,
            duplexMode: edited.duplexMode != base.duplexMode ? edited.duplexMode : nil,
            pageRange: edited.normalizedPageRange != base.normalizedPageRange
                ? (edited.normalizedPageRange ?? "")
                : nil,
            scalingMode: edited.scalingMode != base.scalingMode ? edited.scalingMode : nil,
            collate: edited.collate != base.collate ? edited.collate : nil
        )
    }
}

extension FfiPrintProfile: Identifiable {}

extension FfiPrinterAuthStatus {
    /// `true` when a job can be authenticated (or does not need authentication).
    public var isUsable: Bool { self == .ready || self == .notRequired }
}

extension FfiPrinterState {
    public var displayLabel: String {
        switch self {
        case .idle: "Idle"
        case .processing: "Processing"
        case .stopped: "Stopped"
        case .unknown: "Unknown"
        }
    }
}

extension FfiPrinterTray {
    public var levelPercent: Int? {
        if let level, let maxCapacity, level >= 0, maxCapacity > 0 {
            return min(100, max(0, Int((Double(level) / Double(maxCapacity)) * 100.0)))
        }
        if let level, (0 ... 100).contains(level) {
            return Int(level)
        }
        return nil
    }

    public var isEmpty: Bool {
        if let percent = levelPercent { return percent == 0 }
        return level == 0
    }

    public var isLow: Bool {
        guard let percent = levelPercent else { return false }
        return percent > 0 && percent <= 15
    }

    public var statusLabel: String {
        if isEmpty { return "Empty" }
        if isLow { return "Low" }
        if levelPercent != nil { return "Ok" }
        return "Unknown"
    }
}

extension FfiPrinterMarker {
    public var levelPercent: Int? {
        guard let level, level >= 0 else { return nil }
        let high = highLevel ?? 100
        if high > 0 {
            return min(100, max(0, Int((Double(level) / Double(high)) * 100.0)))
        }
        return min(100, Int(level))
    }

    public var isLow: Bool {
        guard let percent = levelPercent else { return false }
        let threshold = Int(lowLevel ?? 15)
        return percent <= max(10, threshold)
    }
}

extension FfiPrinterStatus {
    public init(
        printerId: String,
        ippConfigured: Bool = true,
        reachable: Bool = true,
        state: FfiPrinterState = .idle,
        acceptingJobs: Bool = true,
        queuedJobCount: Int = 0,
        stateReasons: [String] = [],
        alertDescriptions: [String] = [],
        trays: [FfiPrinterTray] = [],
        markers: [FfiPrinterMarker] = [],
        blockingErrors: [String] = [],
        warnings: [String] = []
    ) {
        self.init(
            printerId: printerId,
            ippConfigured: ippConfigured,
            reachable: reachable,
            state: state,
            acceptingJobs: acceptingJobs,
            queuedJobCount: UInt32(clamping: max(0, queuedJobCount)),
            stateReasons: stateReasons,
            alertDescriptions: alertDescriptions,
            trays: trays,
            markers: markers,
            blockingErrors: blockingErrors,
            warnings: warnings
        )
    }

    /// Status used when the copier cannot be reached (off school Wi-Fi, powered off…).
    public static func unreachable(printerId: String, message: String) -> FfiPrinterStatus {
        FfiPrinterStatus(
            printerId: printerId,
            ippConfigured: true,
            reachable: false,
            state: .unknown,
            acceptingJobs: false,
            queuedJobCount: 0,
            stateReasons: [],
            alertDescriptions: [],
            trays: [],
            markers: [],
            blockingErrors: [message],
            warnings: []
        )
    }

    /// Transient IPP findings that block printing unless the teacher explicitly overrides them.
    public var transientBlockMessages: [String] {
        var messages = blockingErrors
        if messages.isEmpty {
            if !reachable {
                messages.append("Copier unreachable — join school Wi-Fi.")
            } else if state == .stopped {
                messages.append("Copier is stopped.")
            } else if !acceptingJobs {
                messages.append("Copier is not accepting jobs.")
            }
        }
        return messages
    }
}

extension FfiPrintBatchItem: Identifiable {
    public var id: String { assetId }

    public var filename: String? {
        let name = URL(fileURLWithPath: localFilePath).lastPathComponent
        return name.isEmpty ? nil : name
    }

    /// Slot context pills such as `"Circle Time"` or `"Mon 09:00"`.
    public var slotLabels: [String] {
        slotContexts.map { ctx in
            if let label = ctx.slotLabel, !label.isEmpty {
                return label
            }
            return "\(ctx.dayName) \(ctx.timeLabel)"
        }
    }

    /// Non-nil when the Asset is *Already Made* or its `print` Prep Step is already complete.
    public var alreadyReadyReason: String? {
        switch prepPrintState {
        case .alreadyPrinted: "Already printed this week"
        case .alreadyMade: "Marked Already Made"
        case .needsPrint, .noPrintNeeded: nil
        }
    }
}

extension FfiSkippedPrintItem: Identifiable {
    public var id: String { assetId }

    public var filename: String? {
        localFilePath.map { URL(fileURLWithPath: $0).lastPathComponent }
    }

    public static let officeNotCachedReason = "Office file — schedule & sync with Mac to cache PDF"
}

// Classroom Hub Phase 2 FFI value types (`ADR-0016`, Ticket 07).
public typealias CaptureMobileQuickNoteInput = CubbyCoreFFI.CaptureMobileQuickNoteInput
public typealias ClassNotesView = CubbyCoreFFI.ClassNotesView
public typealias CreateMobileClassInput = CubbyCoreFFI.CreateMobileClassInput
public typealias CreateMobileObservationInput = CubbyCoreFFI.CreateMobileObservationInput
public typealias MobileAmbiguousMention = CubbyCoreFFI.MobileAmbiguousMention
public typealias MobileAmbiguousStudentCandidate = CubbyCoreFFI.MobileAmbiguousStudentCandidate
public typealias MobileAutocompleteInsertion = CubbyCoreFFI.MobileAutocompleteInsertion
public typealias MobileAutocompleteState = CubbyCoreFFI.MobileAutocompleteState
public typealias MobileAutocompleteSuggestion = CubbyCoreFFI.MobileAutocompleteSuggestion
public typealias MobileAutocompleteTrigger = CubbyCoreFFI.MobileAutocompleteTrigger
public typealias MobileAutocompleteTriggerKind = CubbyCoreFFI.MobileAutocompleteTriggerKind
public typealias MobileClassSummary = CubbyCoreFFI.MobileClassSummary
public typealias MobileCoverageRadarItem = CubbyCoreFFI.MobileCoverageRadarItem
public typealias MobileLearningDomain = CubbyCoreFFI.MobileLearningDomain
public typealias MobileMatchedStudentMention = CubbyCoreFFI.MobileMatchedStudentMention
public typealias MobileMonthlyReport = CubbyCoreFFI.MobileMonthlyReport
public typealias MobileMonthlyReportStatus = CubbyCoreFFI.MobileMonthlyReportStatus
public typealias MobileObservation = CubbyCoreFFI.MobileObservation
public typealias MobileQuickCaptureOutcome = CubbyCoreFFI.MobileQuickCaptureOutcome
public typealias MobileQuickCaptureParseResult = CubbyCoreFFI.MobileQuickCaptureParseResult
public typealias MobileStudentMatchSource = CubbyCoreFFI.MobileStudentMatchSource
public typealias MobileStudentSummary = CubbyCoreFFI.MobileStudentSummary
public typealias MobileUnmatchedMention = CubbyCoreFFI.MobileUnmatchedMention
public typealias MobileUnsortedNote = CubbyCoreFFI.MobileUnsortedNote
public typealias MobileUnsortedNoteSource = CubbyCoreFFI.MobileUnsortedNoteSource
public typealias PromoteMobileUnsortedNoteInput = CubbyCoreFFI.PromoteMobileUnsortedNoteInput
public typealias StudentTimelineView = CubbyCoreFFI.StudentTimelineView
public typealias UpdateMobileObservationInput = CubbyCoreFFI.UpdateMobileObservationInput

extension MobileObservation: Identifiable {}
extension MobileUnsortedNote: Identifiable {}

// Classroom Hub Phase 3 Photo Coverage FFI value types (`ADR-0016`, Ticket 04).
public typealias ClassPhotosView = CubbyCoreFFI.ClassPhotosView
public typealias CreateMobilePhotoActivityInput = CubbyCoreFFI.CreateMobilePhotoActivityInput
public typealias CreateMobileSemesterInput = CubbyCoreFFI.CreateMobileSemesterInput
public typealias ImportMobileClassroomPhotoBytesInput = CubbyCoreFFI.ImportMobileClassroomPhotoBytesInput
public typealias ImportMobileClassroomPhotoInput = CubbyCoreFFI.ImportMobileClassroomPhotoInput
public typealias MobileActivityCategory = CubbyCoreFFI.MobileActivityCategory
public typealias MobileActivityRosterStudent = CubbyCoreFFI.MobileActivityRosterStudent
public typealias MobileClassroomPhoto = CubbyCoreFFI.MobileClassroomPhoto
public typealias MobileDeselectPhotoForReportResult = CubbyCoreFFI.MobileDeselectPhotoForReportResult
public typealias MobileMoveClassroomPhotosResult = CubbyCoreFFI.MobileMoveClassroomPhotosResult
public typealias MobilePhotoActivityRef = CubbyCoreFFI.MobilePhotoActivityRef
public typealias MobilePhotoActivitySummary = CubbyCoreFFI.MobilePhotoActivitySummary
public typealias MobilePhotoFileState = CubbyCoreFFI.MobilePhotoFileState
public typealias MobilePhotoReportStatus = CubbyCoreFFI.MobilePhotoReportStatus
public typealias MobilePhotoTag = CubbyCoreFFI.MobilePhotoTag
public typealias MobilePhotoTagSource = CubbyCoreFFI.MobilePhotoTagSource
public typealias MobileSelectPhotoForReportOutcome = CubbyCoreFFI.MobileSelectPhotoForReportOutcome
public typealias MobileSemester = CubbyCoreFFI.MobileSemester
public typealias MobileStudentPhotoSummary = CubbyCoreFFI.MobileStudentPhotoSummary
public typealias MobileSyncTagCountsResult = CubbyCoreFFI.MobileSyncTagCountsResult
public typealias PhotoActivityDetailView = CubbyCoreFFI.PhotoActivityDetailView
public typealias UpdateMobilePhotoActivityInput = CubbyCoreFFI.UpdateMobilePhotoActivityInput

extension MobileSemester: Identifiable {}
extension MobilePhotoActivitySummary: Identifiable {}
extension MobilePhotoActivityRef: Identifiable {}
extension MobileClassroomPhoto: Identifiable {}
extension MobileActivityRosterStudent: Identifiable {
    public var id: String { studentId }
}

// Classroom Hub Phase 3 Device-Local FaceCache & CoreML Matcher FFI value types (`ADR-0019`, Ticket 07).
public typealias MobileAcceptFaceTagInput = CubbyCoreFFI.MobileAcceptFaceTagInput
public typealias MobileAcceptFaceTagResult = CubbyCoreFFI.MobileAcceptFaceTagResult
public typealias MobileAcceptFaceTagSource = CubbyCoreFFI.MobileAcceptFaceTagSource
public typealias MobileActivityAnalysisPlan = CubbyCoreFFI.MobileActivityAnalysisPlan
public typealias MobileActivityFaceEvaluation = CubbyCoreFFI.MobileActivityFaceEvaluation
public typealias MobileActivityFaceJobProgress = CubbyCoreFFI.MobileActivityFaceJobProgress
public typealias MobileActivityFaceSuggestion = CubbyCoreFFI.MobileActivityFaceSuggestion
public typealias MobileActivityReviewQueueItem = CubbyCoreFFI.MobileActivityReviewQueueItem
public typealias MobileDetectedFaceInput = CubbyCoreFFI.MobileDetectedFaceInput
public typealias MobileFaceCacheReconcileResult = CubbyCoreFFI.MobileFaceCacheReconcileResult
public typealias MobileFaceMatchCandidate = CubbyCoreFFI.MobileFaceMatchCandidate
public typealias MobileLocalFaceJob = CubbyCoreFFI.MobileLocalFaceJob
public typealias MobileLocalFaceJobStatus = CubbyCoreFFI.MobileLocalFaceJobStatus
public typealias MobileNormalizedFaceBox = CubbyCoreFFI.MobileNormalizedFaceBox
public typealias MobilePendingPhotoTarget = CubbyCoreFFI.MobilePendingPhotoTarget
public typealias MobilePendingReferenceTarget = CubbyCoreFFI.MobilePendingReferenceTarget
public typealias MobileRecordPhotoAnalysisResult = CubbyCoreFFI.MobileRecordPhotoAnalysisResult

extension MobileActivityFaceSuggestion: Identifiable {
    public var id: String { "\(photoId):\(faceId):\(studentId)" }
}

extension MobileActivityReviewQueueItem: Identifiable {
    public var id: String { "\(photoId):\(faceId)" }
}

// Lesson Reflections, Class Pulse & Planning Insights FFI value types (`ADR-0021`).
public typealias CreateMobileLessonReflectionInput = CubbyCoreFFI.CreateMobileLessonReflectionInput
public typealias MobileClassPulse = CubbyCoreFFI.MobileClassPulse
public typealias MobileClassPulseEditSource = CubbyCoreFFI.MobileClassPulseEditSource
public typealias MobileLessonRecentReflections = CubbyCoreFFI.MobileLessonRecentReflections
public typealias MobileLessonReflection = CubbyCoreFFI.MobileLessonReflection
public typealias MobileLessonReflectionSignal = CubbyCoreFFI.MobileLessonReflectionSignal
public typealias MobilePlanningInsights = CubbyCoreFFI.MobilePlanningInsights
public typealias MobilePlanningInsightsInput = CubbyCoreFFI.MobilePlanningInsightsInput
public typealias MobilePlanningInsightsMode = CubbyCoreFFI.MobilePlanningInsightsMode
public typealias MobilePlanningObservation = CubbyCoreFFI.MobilePlanningObservation
public typealias MobilePlanningObservationScope = CubbyCoreFFI.MobilePlanningObservationScope
public typealias MobilePlanningReflection = CubbyCoreFFI.MobilePlanningReflection
public typealias MobilePlanningThemeRef = CubbyCoreFFI.MobilePlanningThemeRef
public typealias MobileReflectionCohortRelation = CubbyCoreFFI.MobileReflectionCohortRelation
public typealias UpdateMobileLessonReflectionInput = CubbyCoreFFI.UpdateMobileLessonReflectionInput
public typealias UpsertMobileClassPulseInput = CubbyCoreFFI.UpsertMobileClassPulseInput

extension MobileLessonReflection: Identifiable {}

// Classroom Hub Phase 4 Storage Accounting, Mobile Offload & Clear Face Cache (`ADR-0020`).
public typealias MobileClassroomStorageSummary = CubbyCoreFFI.MobileClassroomStorageSummary
public typealias MobileClearLocalFaceCacheResult = CubbyCoreFFI.MobileClearLocalFaceCacheResult
public typealias MobileOffloadArchivedPhotosResult = CubbyCoreFFI.MobileOffloadArchivedPhotosResult
public typealias MobileOffloadBlockReason = CubbyCoreFFI.MobileOffloadBlockReason
public typealias MobileOffloadEligibility = CubbyCoreFFI.MobileOffloadEligibility
public typealias MobileSemesterStorageSummary = CubbyCoreFFI.MobileSemesterStorageSummary

extension MobileSemesterStorageSummary: Identifiable {
    public var id: String { semesterId }
}

// Replace an Asset's File FFI value types.
public typealias MobileAffectedLessonSummary = CubbyCoreFFI.MobileAffectedLessonSummary
public typealias MobileAssetReplacementPreflight = CubbyCoreFFI.MobileAssetReplacementPreflight
public typealias MobileAssetReplacementSource = CubbyCoreFFI.MobileAssetReplacementSource
public typealias MobileDuplicateAssetMatch = CubbyCoreFFI.MobileDuplicateAssetMatch
public typealias MobileReplaceAssetFileResult = CubbyCoreFFI.MobileReplaceAssetFileResult
public typealias MobileReplacementProposedFile = CubbyCoreFFI.MobileReplacementProposedFile

public typealias AffectedLessonSummary = MobileAffectedLessonSummary
public typealias AssetReplacementPreflight = MobileAssetReplacementPreflight
public typealias AssetReplacementSource = MobileAssetReplacementSource
public typealias DuplicateAssetMatch = MobileDuplicateAssetMatch
public typealias ReplaceAssetFileResult = MobileReplaceAssetFileResult
public typealias ReplacementProposedFile = MobileReplacementProposedFile

extension MobileAffectedLessonSummary: Identifiable {
    public var id: String { lessonId }
}

extension MobileDuplicateAssetMatch: Identifiable {
    public var id: String { assetId }
}

extension MobileAssetReplacementPreflight {
    /// `true` when resetting prep progress clears `Already Made` or any current/upcoming Prep Steps.
    public var hasPrepProgressToReset: Bool {
        alreadyMade || !completedPrepWeekStarts.isEmpty
    }

    /// `true` when the proposed replacement file changes the Asset's detected file kind.
    public var changesFileKind: Bool {
        currentKind != proposed.kind
    }

    /// `true` when more than one Lesson is affected, or when replacing from a specific Lesson
    /// context and at least one other Lesson is also affected.
    public func affectsOtherLessons(contextLessonId: String? = nil) -> Bool {
        if affectedLessons.count > 1 {
            return true
        }
        if let contextLessonId, !contextLessonId.isEmpty {
            return affectedLessons.contains { $0.lessonId != contextLessonId }
        }
        return false
    }
}
