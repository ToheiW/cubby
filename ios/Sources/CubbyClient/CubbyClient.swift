import CubbyCoreFFI
import CubbyShareStaging
import Foundation
import os

/// Cooperative cancellation token bridged to Rust Tokio so `UIApplication.beginBackgroundTask`'s
/// `expirationHandler` or user cancellation can abort an in-flight peer sync immediately from any
/// actor or thread.
public struct CubbySyncCancellation: Sendable {
    fileprivate let rawToken: SyncCancellationToken

    public init() {
        self.rawToken = SyncCancellationToken()
    }

    public func cancel() {
        rawToken.cancel()
    }

    public var isCancelled: Bool {
        rawToken.isCancelled()
    }
}

private final class SyncProgressClosureAdapter: SyncProgressCallback {
    private let handler: @Sendable (SyncProgress) -> Void

    init(_ handler: @escaping @Sendable (SyncProgress) -> Void) {
        self.handler = handler
    }

    func onProgress(progress: SyncProgress) {
        handler(progress)
    }
}

/// Strictly `nonisolated`, `Sendable` Swift wrapper over `CubbyCoreFFI` (`CubbyMobileEngine` +
/// `PeerSyncClient`).
///
/// Every SQLite, filesystem, MCP, and network operation delegates to UniFFI `async fn` exports
/// backed by Tokio's blocking/async thread pool, ensuring neither `MainActor` nor Swift's
/// cooperative thread pool is ever blocked by synchronous Rust FFI.
public struct CubbyClient: Sendable {
    private let engine: CubbyMobileEngine
    private let syncClient: PeerSyncClient

    private init(engine: CubbyMobileEngine, syncClient: PeerSyncClient) {
        self.engine = engine
        self.syncClient = syncClient
    }

    /// Initializes process-level Rust hygiene (`SIGPIPE` ignore). Safe and idempotent to call at
    /// app startup.
    public static func initializeRuntimeHygiene() {
        cubbyFfiInit()
    }

    /// Opens an existing local Vault or creates a new one at `vaultURL` on Tokio's blocking pool.
    /// Optionally attaches a device-local `FaceCache` strictly outside `vaultURL` (marked
    /// `isExcludedFromBackup = true`).
    public static func openOrCreate(
        at vaultURL: URL,
        faceCacheURL: URL? = nil
    ) async throws -> CubbyClient {
        initializeRuntimeHygiene()
        CubbyLog.client.info(
            "Opening or creating Vault at \(vaultURL.lastPathComponent, privacy: .private)"
        )
        let engine = try await openOrCreateMobileEngine(vaultPath: vaultURL.path)
        let client = CubbyClient(engine: engine, syncClient: PeerSyncClient())
        if let faceCacheURL {
            try await client.configureFaceCache(at: faceCacheURL)
        }
        return client
    }

    /// Opens an existing local Vault at `vaultURL` (failing if `vault.db` does not exist) on
    /// Tokio's blocking pool.
    public static func openExisting(
        at vaultURL: URL,
        faceCacheURL: URL? = nil
    ) async throws -> CubbyClient {
        initializeRuntimeHygiene()
        CubbyLog.client.info(
            "Opening existing Vault at \(vaultURL.lastPathComponent, privacy: .private)"
        )
        let engine = try await openExistingMobileEngine(vaultPath: vaultURL.path)
        let client = CubbyClient(engine: engine, syncClient: PeerSyncClient())
        if let faceCacheURL {
            try await client.configureFaceCache(at: faceCacheURL)
        }
        return client
    }

    /// Prepares the private `Application Support` Vault directory with
    /// `NSFileProtectionCompleteUntilFirstUserAuthentication`, opens/creates the local Vault, and
    /// attaches the device-local `FaceCache` outside `CubbyVault/` (`isExcludedFromBackup = true`).
    public static func openPrivateVault(
        storage: PrivateVaultStorage = .live()
    ) async throws -> CubbyClient {
        let vaultURL = try await storage.prepareVaultDirectory()
        return try await openOrCreate(at: vaultURL, faceCacheURL: storage.faceCacheDatabaseURL)
    }

    /// Canonical filesystem path of the active private Vault (cached in memory; non-blocking).
    public var vaultPath: String {
        engine.vaultPath()
    }

    /// Canonical directory URL of the active private Vault (cached in memory; non-blocking).
    public var vaultURL: URL {
        URL(fileURLWithPath: engine.vaultPath(), isDirectory: true)
    }

    /// Static system instructions for `McpMode::EmbeddedMobile` (in-memory; non-blocking).
    public var mcpInstructions: String {
        engine.mcpInstructions()
    }

    /// Forces Rust to drop and reopen its SQLite handle (e.g. after bootstrap or Vault reset).
    public func reloadVault() async throws {
        CubbyLog.client.info("Reloading Vault SQLite handle")
        try await engine.reloadVault()
    }

    // MARK: - Coarse Read Models

    public func today(dateOverride: String? = nil) async throws -> TodayView {
        try await engine.getToday(dateOverride: dateOverride)
    }

    public func timetableWeek(weekDate: String? = nil) async throws -> TimetableWeekView {
        try await engine.getTimetableWeek(weekDate: weekDate)
    }

    public func prepChecklist(
        weekDate: String? = nil,
        todayOverride: String? = nil
    ) async throws -> PrepChecklistView {
        try await engine.getPrepChecklist(weekDate: weekDate, todayOverride: todayOverride)
    }

    public func calendarMonth(
        year: Int32,
        month: UInt32,
        todayOverride: String? = nil
    ) async throws -> CalendarMonthView {
        try await engine.getCalendarMonth(year: year, month: month, todayOverride: todayOverride)
    }

    public func searchVault(
        query: String,
        limitPerGroup: UInt32? = nil,
        todayOverride: String? = nil
    ) async throws -> SearchView {
        try await engine.searchVault(
            query: query,
            limitPerGroup: limitPerGroup,
            todayOverride: todayOverride
        )
    }

    public func library() async throws -> LibraryView {
        try await engine.getLibrary()
    }

    public func lessonDetail(lessonId: String) async throws -> LessonDetailView {
        try await engine.getLessonDetail(lessonId: lessonId)
    }

    public func assetDetail(assetId: String) async throws -> AssetDetailView {
        try await engine.getAssetDetail(assetId: assetId)
    }

    public func inbox() async throws -> InboxView {
        try await engine.getInbox()
    }

    public func syncStatus(peerDeviceId: String? = nil) async throws -> SyncStatusView {
        try await engine.getSyncStatus(peerDeviceId: peerDeviceId)
    }

    // MARK: - Typed Domain Mutations

    public func updateLesson(
        lessonId: String,
        title: String? = nil,
        aimsMarkdown: String? = nil
    ) async throws -> LessonDetailView {
        try await engine.updateLesson(
            lessonId: lessonId,
            title: title,
            aimsMarkdown: aimsMarkdown
        )
    }

    public func updateAsset(
        assetId: String,
        title: String? = nil,
        notesMarkdown: String? = nil
    ) async throws -> AssetDetailView {
        try await engine.updateAsset(
            assetId: assetId,
            title: title,
            notesMarkdown: notesMarkdown
        )
    }

    public func togglePrepStep(
        weekStartDate: String,
        assetId: String,
        step: String
    ) async throws -> PrepChecklistView {
        try await engine.togglePrepStep(
            weekStartDate: weekStartDate,
            assetId: assetId,
            step: step
        )
    }

    public func setPrepStep(
        weekStartDate: String,
        assetId: String,
        step: String,
        completed: Bool
    ) async throws -> PrepChecklistView {
        try await engine.setPrepStep(
            weekStartDate: weekStartDate,
            assetId: assetId,
            step: step,
            completed: completed
        )
    }

    public func setAssetAlreadyMade(
        assetId: String,
        alreadyMade: Bool
    ) async throws -> AssetDetailView {
        try await engine.setAssetAlreadyMade(assetId: assetId, alreadyMade: alreadyMade)
    }

    public func toggleCalendarTodo(
        todoId: String,
        completed: Bool
    ) async throws -> MobileCalendarTodo {
        try await engine.toggleCalendarTodo(todoId: todoId, completed: completed)
    }

    public func createCalendarTodo(
        _ input: CreateMobileTodoInput
    ) async throws -> MobileCalendarTodo {
        try await engine.createCalendarTodo(input: input)
    }

    public func updateCalendarTodo(
        _ input: UpdateMobileTodoInput
    ) async throws -> MobileCalendarTodo {
        try await engine.updateCalendarTodo(input: input)
    }

    public func deleteCalendarTodo(todoId: String) async throws {
        try await engine.deleteCalendarTodo(todoId: todoId)
    }

    public func createCalendarEvent(
        _ input: CreateMobileEventInput
    ) async throws -> MobileCalendarEvent {
        try await engine.createCalendarEvent(input: input)
    }

    public func updateCalendarEvent(
        _ input: UpdateMobileEventInput
    ) async throws -> MobileCalendarEvent {
        try await engine.updateCalendarEvent(input: input)
    }

    public func deleteCalendarEvent(
        eventId: String,
        deleteLinkedTodos: Bool
    ) async throws {
        try await engine.deleteCalendarEvent(
            eventId: eventId,
            deleteLinkedTodos: deleteLinkedTodos
        )
    }

    public func fileInboxItems(
        _ input: MobileFileInboxInput
    ) async throws -> [MobileAssetSummary] {
        try await engine.fileInboxItems(input: input)
    }

    public func trashInboxItems(relativePaths: [String]) async throws -> UInt32 {
        try await engine.trashInboxItems(relativePaths: relativePaths)
    }

    public func ingestStagedInboxFile(
        stagedPath: String,
        suggestedFilename: String? = nil
    ) async throws -> MobileInboxItem {
        try await engine.ingestStagedInboxFile(
            stagedPath: stagedPath,
            suggestedFilename: suggestedFilename
        )
    }

    public func saveGeneratedPdfAsset(
        _ input: SaveGeneratedPdfAssetInput
    ) async throws -> MobileAssetSummary {
        try await engine.saveGeneratedPdfAsset(input: input)
    }

    public func inspectAssetReplacement(
        assetId: String,
        source: AssetReplacementSource
    ) async throws -> AssetReplacementPreflight {
        try await engine.inspectAssetReplacement(assetId: assetId, source: source)
    }

    public func replaceAssetFile(
        assetId: String,
        source: AssetReplacementSource,
        resetPrepProgress: Bool = true
    ) async throws -> ReplaceAssetFileResult {
        try await engine.replaceAssetFile(
            assetId: assetId,
            source: source,
            resetPrepProgress: resetPrepProgress
        )
    }

    public func linkAssetToLesson(
        assetId: String,
        lessonId: String,
        inheritLessonThemes: Bool = true
    ) async throws -> MobileAssetSummary {
        try await engine.linkAssetToLesson(
            assetId: assetId,
            lessonId: lessonId,
            inheritLessonThemes: inheritLessonThemes
        )
    }

    public func refreshInboxManifest() async throws -> InboxView {
        try await engine.refreshInboxManifest()
    }

    // MARK: - Classroom Hub (`Class → Notes` & `Class → Roster`, Phase 2)

    public func classNotes(
        classId: String? = nil,
        todayOverride: String? = nil
    ) async throws -> ClassNotesView {
        try await engine.getClassNotes(classId: classId, todayOverride: todayOverride)
    }

    public func studentTimeline(
        studentId: String,
        todayOverride: String? = nil
    ) async throws -> StudentTimelineView {
        try await engine.getStudentTimeline(studentId: studentId, todayOverride: todayOverride)
    }

    public func parseQuickCapture(
        classId: String,
        rawText: String
    ) async throws -> MobileQuickCaptureParseResult {
        try await engine.parseQuickCapture(classId: classId, rawText: rawText)
    }

    public func quickCaptureAutocomplete(
        classId: String,
        text: String,
        cursorByte: UInt32
    ) async throws -> MobileAutocompleteState {
        try await engine.getQuickCaptureAutocomplete(
            classId: classId,
            text: text,
            cursorByte: cursorByte
        )
    }

    public static func formatQuickCaptureToken(
        kind: MobileAutocompleteTriggerKind,
        label: String
    ) -> String {
        CubbyCoreFFI.formatQuickCaptureToken(kind: kind, label: label)
    }

    public static func applyQuickCaptureCompletion(
        text: String,
        trigger: MobileAutocompleteTrigger,
        completionValue: String
    ) -> MobileAutocompleteInsertion {
        CubbyCoreFFI.applyQuickCaptureCompletion(
            text: text,
            trigger: trigger,
            completionValue: completionValue
        )
    }

    public static func resolveAmbiguousMention(
        in text: String,
        rawToken: String,
        studentShortName: String
    ) -> String {
        CubbyCoreFFI.resolveAmbiguousMentionInText(
            text: text,
            rawToken: rawToken,
            studentShortName: studentShortName
        )
    }

    public func createClass(
        _ input: CreateMobileClassInput
    ) async throws -> MobileClassSummary {
        try await engine.createClass(input: input)
    }

    public func createObservation(
        _ input: CreateMobileObservationInput
    ) async throws -> MobileObservation {
        try await engine.createObservation(input: input)
    }

    public func updateObservation(
        _ input: UpdateMobileObservationInput
    ) async throws -> MobileObservation {
        try await engine.updateObservation(input: input)
    }

    public func deleteObservation(observationId: String) async throws {
        try await engine.deleteObservation(observationId: observationId)
    }

    public func getObservation(id: String) async throws -> MobileObservation? {
        try await engine.getObservation(observationId: id)
    }

    public func getUnsortedNote(id: String) async throws -> MobileUnsortedNote? {
        try await engine.getUnsortedNote(noteId: id)
    }

    public func captureQuickNote(
        _ input: CaptureMobileQuickNoteInput
    ) async throws -> MobileQuickCaptureOutcome {
        try await engine.captureQuickNote(input: input)
    }

    public func promoteUnsortedNote(
        _ input: PromoteMobileUnsortedNoteInput
    ) async throws -> MobileObservation {
        try await engine.promoteUnsortedNote(input: input)
    }

    public func dismissUnsortedNote(noteId: String) async throws {
        try await engine.dismissUnsortedNote(noteId: noteId)
    }

    // MARK: - Lesson Reflections, Class Pulse & Planning Insights (`ADR-0021`)

    /// Lists Lesson Reflections newest first by Lesson and/or Class (at least one is required).
    public func lessonReflections(
        lessonId: String? = nil,
        classId: String? = nil,
        taughtOnFrom: String? = nil,
        limit: UInt32? = nil
    ) async throws -> [MobileLessonReflection] {
        try await engine.listLessonReflections(
            lessonId: lessonId,
            classId: classId,
            taughtOnFrom: taughtOnFrom,
            limit: limit
        )
    }

    /// Latest Lesson Reflections (default 2) plus the total count for one Lesson, annotated with
    /// relative age and cohort relation to `activeClassId` (defaults to the first active Class).
    public func lessonRecentReflections(
        lessonId: String,
        activeClassId: String? = nil,
        limit: UInt32? = nil,
        asOfDate: String? = nil
    ) async throws -> MobileLessonRecentReflections {
        try await engine.getLessonRecentReflections(
            lessonId: lessonId,
            activeClassId: activeClassId,
            limit: limit,
            asOfDate: asOfDate
        )
    }

    public func createLessonReflection(
        _ input: CreateMobileLessonReflectionInput
    ) async throws -> MobileLessonReflection {
        try await engine.createLessonReflection(input: input)
    }

    public func updateLessonReflection(
        _ input: UpdateMobileLessonReflectionInput
    ) async throws -> MobileLessonReflection {
        try await engine.updateLessonReflection(input: input)
    }

    public func deleteLessonReflection(reflectionId: String) async throws {
        try await engine.deleteLessonReflection(reflectionId: reflectionId)
    }

    /// Class Pulse for `classId` (or the first active Class when `nil`); `nil` when none exists.
    public func classPulse(classId: String? = nil) async throws -> MobileClassPulse? {
        try await engine.getClassPulse(classId: classId)
    }

    public func upsertClassPulse(
        _ input: UpsertMobileClassPulseInput
    ) async throws -> MobileClassPulse {
        try await engine.upsertClassPulse(input: input)
    }

    public func planningInsights(
        _ input: MobilePlanningInsightsInput
    ) async throws -> MobilePlanningInsights {
        try await engine.getPlanningInsights(input: input)
    }

    /// Toggles whether Observations tagged with a Learning Domain feed AI planning.
    public func setLearningDomainIncludeInPlanning(
        domainId: String,
        includeInPlanning: Bool
    ) async throws -> MobileLearningDomain {
        try await engine.setLearningDomainIncludeInPlanning(
            domainId: domainId,
            includeInPlanning: includeInPlanning
        )
    }

    // MARK: - Classroom Photo Coverage (`Class → Photos`, Phase 3 Ticket 04)

    public func classPhotos(
        classId: String? = nil,
        semesterId: String? = nil,
        todayOverride: String? = nil
    ) async throws -> ClassPhotosView {
        try await engine.getClassPhotos(
            classId: classId,
            semesterId: semesterId,
            todayOverride: todayOverride
        )
    }

    public func createSemester(_ input: CreateMobileSemesterInput) async throws -> MobileSemester {
        try await engine.createSemester(input: input)
    }

    public func photoActivityDetail(activityId: String) async throws -> PhotoActivityDetailView {
        try await engine.getPhotoActivityDetail(activityId: activityId)
    }

    public func createPhotoActivity(
        _ input: CreateMobilePhotoActivityInput
    ) async throws -> MobilePhotoActivitySummary {
        try await engine.createPhotoActivity(input: input)
    }

    public func updatePhotoActivity(
        _ input: UpdateMobilePhotoActivityInput
    ) async throws -> MobilePhotoActivitySummary {
        try await engine.updatePhotoActivity(input: input)
    }

    public func setPhotoActivityCover(
        activityId: String,
        fromPhotoId photoId: String
    ) async throws -> MobilePhotoActivitySummary {
        try await engine.setPhotoActivityCoverFromPhoto(
            activityId: activityId,
            photoId: photoId
        )
    }

    public func setPhotoActivityCover(
        activityId: String,
        fromFilePath sourcePath: String
    ) async throws -> MobilePhotoActivitySummary {
        try await engine.setPhotoActivityCoverFromFile(
            activityId: activityId,
            sourcePath: sourcePath
        )
    }

    public func setPhotoActivityCover(
        activityId: String,
        filename: String,
        bytes: Data
    ) async throws -> MobilePhotoActivitySummary {
        try await engine.setPhotoActivityCoverFromBytes(
            activityId: activityId,
            filename: filename,
            bytes: bytes
        )
    }

    public func clearPhotoActivityCover(
        activityId: String
    ) async throws -> MobilePhotoActivitySummary {
        try await engine.clearPhotoActivityCover(activityId: activityId)
    }

    public func importClassroomPhotos(
        activityId: String?,
        files: [ImportMobileClassroomPhotoInput]
    ) async throws -> [MobileClassroomPhoto] {
        try await engine.importClassroomPhotosFromFiles(activityId: activityId, items: files)
    }

    public func importClassroomPhotos(
        activityId: String?,
        bytes: [ImportMobileClassroomPhotoBytesInput]
    ) async throws -> [MobileClassroomPhoto] {
        try await engine.importClassroomPhotosFromBytes(activityId: activityId, items: bytes)
    }

    public func unassignedClassroomPhotos() async throws -> [MobileClassroomPhoto] {
        try await engine.getUnassignedClassroomPhotos()
    }

    public func moveClassroomPhotos(
        photoIds: [String],
        toActivityId destinationActivityId: String?
    ) async throws -> MobileMoveClassroomPhotosResult {
        try await engine.moveClassroomPhotos(
            photoIds: photoIds,
            destinationActivityId: destinationActivityId
        )
    }

    public func deleteClassroomPhotos(photoIds: [String]) async throws -> UInt32 {
        try await engine.deleteClassroomPhotos(photoIds: photoIds)
    }

    public func setActivityStudentPhotoCount(
        activityId: String,
        studentId: String,
        photoCount: UInt32
    ) async throws -> PhotoActivityDetailView {
        try await engine.setActivityStudentPhotoCount(
            activityId: activityId,
            studentId: studentId,
            photoCount: photoCount
        )
    }

    public func syncActivityTagCounts(activityId: String) async throws -> MobileSyncTagCountsResult {
        try await engine.syncActivityTagCounts(activityId: activityId)
    }

    public func setClassroomPhotoTag(
        photoId: String,
        studentId: String,
        tagged: Bool
    ) async throws -> MobileClassroomPhoto {
        try await engine.setClassroomPhotoTag(
            photoId: photoId,
            studentId: studentId,
            tagged: tagged
        )
    }

    public func selectPhotoForReport(
        studentId: String,
        photoId: String,
        confirmFourthPhoto: Bool = false
    ) async throws -> MobileSelectPhotoForReportOutcome {
        try await engine.selectPhotoForReport(
            studentId: studentId,
            photoId: photoId,
            confirmFourthPhoto: confirmFourthPhoto
        )
    }

    public func deselectPhotoForReport(
        studentId: String,
        photoId: String
    ) async throws -> MobileDeselectPhotoForReportResult {
        try await engine.deselectPhotoForReport(studentId: studentId, photoId: photoId)
    }

    // MARK: - Device-Local FaceCache & On-Device CoreML Matcher (`ADR-0019`, Ticket 07)

    /// Opens and attaches the device-local `FaceCache` at `faceCacheURL` (strictly outside the
    /// Vault directory) and marks its parent directory & SQLite file `isExcludedFromBackup = true`.
    public func configureFaceCache(at faceCacheURL: URL) async throws {
        let parentDir = faceCacheURL.deletingLastPathComponent()
        try await CubbyBlockingExecutor.run {
            try FileManager.default.createDirectory(
                at: parentDir,
                withIntermediateDirectories: true
            )
            try PrivateVaultStorage.excludeFromBackup(at: parentDir)
        }
        try await engine.configureFaceCache(faceCachePath: faceCacheURL.path)
        try await CubbyBlockingExecutor.run {
            for suffix in ["", "-wal", "-shm"] {
                let candidate = URL(fileURLWithPath: faceCacheURL.path + suffix)
                if FileManager.default.fileExists(atPath: candidate.path) {
                    try? PrivateVaultStorage.excludeFromBackup(at: candidate)
                }
            }
        }
    }

    public func activityFaceEvaluation(
        activityId: String,
        activeModelId: String
    ) async throws -> MobileActivityFaceEvaluation {
        try await engine.getActivityFaceEvaluation(
            activityId: activityId,
            activeModelId: activeModelId
        )
    }

    public func prepareActivityFaceAnalysis(
        activityId: String,
        activeModelId: String
    ) async throws -> MobileActivityAnalysisPlan {
        try await engine.prepareActivityFaceAnalysis(
            activityId: activityId,
            activeModelId: activeModelId
        )
    }

    @discardableResult
    public func storeFaceEnrolmentEmbedding(
        faceReferenceId: String,
        modelId: String,
        embedding: [Float]
    ) async throws -> Bool {
        try await engine.storeFaceEnrolmentEmbedding(
            faceReferenceId: faceReferenceId,
            modelId: modelId,
            embedding: embedding
        )
    }

    @discardableResult
    public func recordPhotoFaceAnalysis(
        photoId: String,
        modelId: String,
        faces: [MobileDetectedFaceInput]
    ) async throws -> MobileRecordPhotoAnalysisResult {
        try await engine.recordPhotoFaceAnalysis(
            photoId: photoId,
            modelId: modelId,
            faces: faces
        )
    }

    public func markPhotoFaceUnreadable(
        photoId: String,
        modelId: String?,
        reason: String
    ) async throws {
        try await engine.markPhotoFaceUnreadable(
            photoId: photoId,
            modelId: modelId,
            reason: reason
        )
    }

    @discardableResult
    public func checkpointLocalFaceJob(
        activityId: String,
        status: MobileLocalFaceJobStatus,
        cursorPhotoId: String?,
        message: String?
    ) async throws -> MobileLocalFaceJob {
        try await engine.checkpointLocalFaceJob(
            activityId: activityId,
            status: status,
            cursorPhotoId: cursorPhotoId,
            message: message
        )
    }

    @discardableResult
    public func acceptFaceSuggestion(
        _ input: MobileAcceptFaceTagInput
    ) async throws -> MobileAcceptFaceTagResult {
        try await engine.acceptFaceSuggestion(input: input)
    }

    public func rejectFaceSuggestion(
        photoId: String,
        studentId: String,
        faceBox: MobileNormalizedFaceBox
    ) async throws {
        try await engine.rejectFaceSuggestion(
            photoId: photoId,
            studentId: studentId,
            faceBox: faceBox
        )
    }

    public func dismissFaceBox(
        photoId: String,
        faceBox: MobileNormalizedFaceBox
    ) async throws {
        try await engine.dismissFaceBox(photoId: photoId, faceBox: faceBox)
    }

    @discardableResult
    public func reconcileFaceCache(
        activeModelId: String? = nil
    ) async throws -> MobileFaceCacheReconcileResult {
        try await engine.reconcileFaceCache(activeModelId: activeModelId)
    }

    // MARK: - Classroom Storage, Safe Local Offload & Clear Face Cache (`ADR-0020`)

    public func classroomStorageSummary() async throws -> MobileClassroomStorageSummary {
        try await engine.classroomStorageSummary()
    }

    public func checkMobileOffloadEligibility() async throws -> MobileOffloadEligibility {
        try await engine.checkMobileOffloadEligibility()
    }

    @discardableResult
    public func offloadArchivedSemesterPhotos(
        semesterId: String? = nil
    ) async throws -> MobileOffloadArchivedPhotosResult {
        try await engine.offloadArchivedSemesterPhotos(semesterId: semesterId)
    }

    @discardableResult
    public func clearLocalFaceCache() async throws -> MobileClearLocalFaceCacheResult {
        try await engine.clearLocalFaceCache()
    }

    // MARK: - Embedded MCP (`McpMode::EmbeddedMobile`)

    public func mcpListToolsJSON() async throws -> String {
        try await engine.mcpListToolsJson()
    }

    public func mcpCallToolJSON(name: String, argumentsJSON: String) async throws -> String {
        try await engine.mcpCallToolJson(name: name, argumentsJson: argumentsJSON)
    }

    // MARK: - Direct School-Copier Printing (`ADR-0017`)

    /// Attaches (or clears) the Swift host callback bridging Keychain-stored printers, out-of-Vault
    /// Office PDF cache lookups, and `PDFKit` preparation into `McpMode::EmbeddedMobile`.
    public func attachMobilePrintHost(_ host: (any MobilePrintHostCallback)?) async throws {
        try await engine.attachMobilePrintHost(host: host)
    }

    public func listPrintProfiles() async throws -> [FfiPrintProfile] {
        try await engine.listPrintProfiles()
    }

    public func resolvePrintBatch(
        target: FfiPrintBatchTarget
    ) async throws -> FfiResolvedPrintBatch {
        try await engine.resolvePrintBatch(target: target)
    }

    public func updateAssetPrintDefaults(
        assetId: String,
        profileId: String?,
        overrides: FfiPrintSettingsPatch
    ) async throws -> AssetDetailView {
        try await engine.updateAssetPrintDefaults(
            assetId: assetId,
            profileId: profileId,
            overrides: overrides
        )
    }

    public func markPrintPrepStepsComplete(
        weekStartDate: String,
        assetIds: [String]
    ) async throws -> UInt32 {
        try await engine.markPrintPrepStepsComplete(
            weekStartDate: weekStartDate,
            assetIds: assetIds
        )
    }

    public func queryDirectPrinterStatus(
        printer: FfiProvisionedPrinter,
        timeoutMs: UInt32? = nil
    ) async throws -> FfiPrinterStatus {
        try await engine.queryDirectPrinterStatus(printer: printer, timeoutMs: timeoutMs)
    }

    public func submitDirectPjlPdfJob(
        printer: FfiProvisionedPrinter,
        jobName: String,
        settings: FfiPrintSettings,
        pdfBytes: Data,
        timeoutMs: UInt32? = nil
    ) async throws -> FfiDirectJobSubmission {
        try await engine.submitDirectPjlPdfJob(
            printer: printer,
            jobName: jobName,
            settings: settings,
            pdfBytes: pdfBytes,
            timeoutMs: timeoutMs
        )
    }

    // MARK: - Pinned-TLS Peer Sync (`PeerSyncClient`)

    public func fetchPrintProvisioning(
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation? = nil
    ) async throws -> FfiPrintProvisioningPayload? {
        try await syncClient.fetchPrintProvisioning(
            config: config,
            cancelToken: cancellation?.rawToken
        )
    }

    public func syncOfficePrintPdfs(
        config: PeerSyncConfig,
        cacheDir: String,
        todayIso: String? = nil,
        cancellation: CubbySyncCancellation? = nil
    ) async throws -> FfiOfficePdfSyncResult? {
        try await syncClient.syncOfficePrintPdfs(
            config: config,
            cacheDir: cacheDir,
            todayIso: todayIso,
            cancelToken: cancellation?.rawToken
        )
    }

    public static func pairWithMac(
        host: String,
        port: UInt16,
        certFingerprint: String,
        pairingCode: String,
        deviceId: String,
        deviceName: String
    ) async throws -> MobilePairResult {
        initializeRuntimeHygiene()
        let syncClient = PeerSyncClient()
        CubbyLog.sync.info(
            "Starting pinned-TLS pairing host=\(host, privacy: .private) port=\(port, privacy: .public)"
        )
        return try await syncClient.pair(
            host: host,
            port: port,
            certFingerprint: certFingerprint,
            pairingCode: pairingCode,
            deviceId: deviceId,
            deviceName: deviceName
        )
    }

    public func pairWithMac(
        host: String,
        port: UInt16,
        certFingerprint: String,
        pairingCode: String,
        deviceId: String,
        deviceName: String
    ) async throws -> MobilePairResult {
        CubbyLog.sync.info(
            "Starting pinned-TLS pairing host=\(host, privacy: .private) port=\(port, privacy: .public)"
        )
        return try await syncClient.pair(
            host: host,
            port: port,
            certFingerprint: certFingerprint,
            pairingCode: pairingCode,
            deviceId: deviceId,
            deviceName: deviceName
        )
    }

    public func syncWithPeer(
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation? = nil,
        onProgress: (@Sendable (SyncProgress) -> Void)? = nil
    ) async throws -> SyncSummary {
        let adapter = onProgress.map { SyncProgressClosureAdapter($0) }
        CubbyLog.sync.info(
            "Starting peer sync host=\(config.host, privacy: .private) port=\(config.port, privacy: .public)"
        )
        let summary = try await syncClient.syncWithPeer(
            vaultPath: engine.vaultPath(),
            config: config,
            progressCallback: adapter,
            cancelToken: cancellation?.rawToken
        )
        if summary.didBootstrap {
            try await engine.reloadVault()
        }
        return summary
    }

    /// Static variant for bootstrapping a freshly reset Vault directory before opening `CubbyClient`.
    public static func syncWithPeer(
        vaultPath: String,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation? = nil,
        onProgress: (@Sendable (SyncProgress) -> Void)? = nil
    ) async throws -> SyncSummary {
        initializeRuntimeHygiene()
        let syncClient = PeerSyncClient()
        let adapter = onProgress.map { SyncProgressClosureAdapter($0) }
        return try await syncClient.syncWithPeer(
            vaultPath: vaultPath,
            config: config,
            progressCallback: adapter,
            cancelToken: cancellation?.rawToken
        )
    }
}
