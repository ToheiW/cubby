@_exported import CubbyShareStaging
import CubbyCoreFFI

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
