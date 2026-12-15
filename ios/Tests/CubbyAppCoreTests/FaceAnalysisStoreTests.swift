import CubbyAppCore
import CubbyClient
import CubbyFaceCoreML
import CubbySync
import Foundation
import os
import SQLite3
import Testing

// MARK: - Deterministic Test Doubles (Thin OS / Inference Seams)

private nonisolated final class StubPowerThermalMonitor: DevicePowerThermalMonitor, Sendable {
    private struct State: Sendable {
        var snapshot: DevicePowerThermalSnapshot
        var continuations: [UUID: AsyncStream<DevicePowerThermalSnapshot>.Continuation] = [:]
    }

    private let state: OSAllocatedUnfairLock<State>

    init(initial: DevicePowerThermalSnapshot = DevicePowerThermalSnapshot()) {
        self.state = OSAllocatedUnfairLock(initialState: State(snapshot: initial))
    }

    func currentSnapshot() -> DevicePowerThermalSnapshot {
        state.withLock { $0.snapshot }
    }

    func setSnapshot(_ newSnapshot: DevicePowerThermalSnapshot) {
        let continuations = state.withLock { s -> [AsyncStream<DevicePowerThermalSnapshot>.Continuation] in
            s.snapshot = newSnapshot
            return Array(s.continuations.values)
        }
        for cont in continuations {
            cont.yield(newSnapshot)
        }
    }

    func snapshotsStream() -> AsyncStream<DevicePowerThermalSnapshot> {
        let id = UUID()
        return AsyncStream { continuation in
            let initial = state.withLock { s -> DevicePowerThermalSnapshot in
                s.continuations[id] = continuation
                return s.snapshot
            }
            continuation.yield(initial)
            continuation.onTermination = { [weak self] _ in
                _ = self?.state.withLock { s in
                    s.continuations.removeValue(forKey: id)
                }
            }
        }
    }
}

private nonisolated final class ScriptedFaceInferenceExecutor: FaceInferenceExecutor, Sendable {
    typealias Handler = @Sendable (URL) async throws -> FaceInferenceOutput

    private struct State: Sendable {
        var photoCalls: [String] = []
        var enrolmentCalls: [String] = []
        var photoHandlersByFilename: [String: Handler] = [:]
        var enrolmentHandlersByFilename: [String: Handler] = [:]
        var defaultPhotoOutput: FaceInferenceOutput
        var defaultEnrolmentOutput: FaceInferenceOutput
    }

    let modelId: String
    private let state: OSAllocatedUnfairLock<State>

    init(modelId: String = FaceModelConstants.modelId) {
        self.modelId = modelId
        self.state = OSAllocatedUnfairLock(
            initialState: State(
                defaultPhotoOutput: FaceInferenceOutput(
                    modelId: modelId,
                    imageWidth: 1000,
                    imageHeight: 1000,
                    faces: []
                ),
                defaultEnrolmentOutput: FaceInferenceOutput(
                    modelId: modelId,
                    imageWidth: 1000,
                    imageHeight: 1000,
                    faces: []
                )
            )
        )
    }

    var photoCallFilenames: [String] {
        state.withLock { $0.photoCalls }
    }

    var enrolmentCallFilenames: [String] {
        state.withLock { $0.enrolmentCalls }
    }

    func setPhotoHandler(filename: String, _ handler: @escaping Handler) {
        state.withLock { $0.photoHandlersByFilename[filename] = handler }
    }

    func setEnrolmentHandler(filename: String, _ handler: @escaping Handler) {
        state.withLock { $0.enrolmentHandlersByFilename[filename] = handler }
    }

    func detectAndEmbedPhoto(at imageURL: URL) async throws -> FaceInferenceOutput {
        let filename = imageURL.lastPathComponent
        let (handler, fallback) = state.withLock { s -> (Handler?, FaceInferenceOutput) in
            s.photoCalls.append(filename)
            return (s.photoHandlersByFilename[filename], s.defaultPhotoOutput)
        }
        if let handler {
            return try await handler(imageURL)
        }
        return fallback
    }

    func detectAndEmbedEnrolment(at imageURL: URL) async throws -> FaceInferenceOutput {
        let filename = imageURL.lastPathComponent
        let (handler, fallback) = state.withLock { s -> (Handler?, FaceInferenceOutput) in
            s.enrolmentCalls.append(filename)
            return (s.enrolmentHandlersByFilename[filename], s.defaultEnrolmentOutput)
        }
        if let handler {
            return try await handler(imageURL)
        }
        return fallback
    }
}

private nonisolated final class MutatingSyncPeerGateway: SyncPeerGateway, Sendable {
    private let onSync: @Sendable (CubbyClient) async throws -> Void

    init(onSync: @escaping @Sendable (CubbyClient) async throws -> Void) {
        self.onSync = onSync
    }

    func pairWithMac(
        client: CubbyClient,
        host: String,
        port: UInt16,
        certFingerprint: String,
        pairingCode: String,
        deviceId: String,
        deviceName: String
    ) async throws -> MobilePairResult {
        MobilePairResult(
            protocolVersion: 1,
            bearerToken: "tok",
            vaultId: "v1",
            serverDeviceId: "mac-1",
            serverDeviceName: "MacBook",
            certFingerprint: certFingerprint
        )
    }

    func syncWithPeer(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?,
        onProgress: (@Sendable (SyncProgress) -> Void)?
    ) async throws -> SyncSummary {
        try await onSync(client)
        return SyncSummary(
            didBootstrap: false,
            vaultId: config.expectedVaultId ?? "v1",
            serverDeviceId: "mac-1",
            serverDeviceName: "MacBook",
            pushedOps: 0,
            pulledOps: 3,
            uploadedBlobs: 0,
            downloadedBlobs: 0,
            noteConflictsMerged: 0,
            prepUnionsMerged: 0,
            oversizedInboxWarnings: []
        )
    }

    func fetchPrintProvisioning(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiPrintProvisioningPayload? {
        nil
    }

    func syncOfficePrintPdfs(
        client: CubbyClient,
        config: PeerSyncConfig,
        cacheDir: String,
        todayIso: String?,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiOfficePdfSyncResult? {
        nil
    }
}

// MARK: - Helpers

private nonisolated func unitEmbedding(axis: Int, secondary: (Int, Float)? = nil) -> [Float] {
    var vec = [Float](repeating: 0.0, count: FaceModelConstants.embeddingDim)
    vec[axis] = 1.0
    if let (idx, weight) = secondary {
        vec[idx] = weight
    }
    return FaceGeometry.l2Normalize(vec) ?? vec
}

private nonisolated func makeDetectedFace(
    box: CubbyFaceCoreML.NormalizedFaceBox = .init(x: 0.15, y: 0.15, w: 0.30, h: 0.30),
    score: Float = 0.94,
    sharpness: Float = 82.0,
    frontal: Bool = true,
    embedding: [Float]
) -> DetectedFaceResult {
    DetectedFaceResult(
        faceBox: box,
        pixelWidth: 200,
        pixelHeight: 200,
        score: score,
        sharpness: sharpness,
        frontal: frontal,
        landmarks: [[0.25, 0.25], [0.35, 0.25], [0.30, 0.32], [0.26, 0.38], [0.34, 0.38]],
        embedding: embedding
    )
}

private nonisolated func executeVaultSQL(_ statements: [String], vaultURL: URL) throws {
    let dbPath = vaultURL.appendingPathComponent("vault.db").path
    var db: OpaquePointer?
    guard sqlite3_open(dbPath, &db) == SQLITE_OK, let db else {
        throw NSError(
            domain: "FaceAnalysisStoreTests",
            code: 1,
            userInfo: [NSLocalizedDescriptionKey: "Failed to open vault.db"]
        )
    }
    defer { sqlite3_close(db) }

    for sql in statements {
        var errMsg: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
        if rc != SQLITE_OK {
            let message = errMsg.map { String(cString: $0) } ?? "SQLite error \(rc)"
            sqlite3_free(errMsg)
            throw NSError(
                domain: "FaceAnalysisStoreTests",
                code: Int(rc),
                userInfo: [NSLocalizedDescriptionKey: message]
            )
        }
    }
}

private nonisolated func seedConsentedStudentWithEnrolmentFile(
    vaultURL: URL,
    studentId: String,
    referenceId: String,
    filename: String,
    fileBytes: Data
) throws {
    let enrolDir = vaultURL
        .appendingPathComponent("classroom_photos", isDirectory: true)
        .appendingPathComponent("enrolments", isDirectory: true)
        .appendingPathComponent(referenceId, isDirectory: true)
    try FileManager.default.createDirectory(at: enrolDir, withIntermediateDirectories: true)
    let fileURL = enrolDir.appendingPathComponent(filename)
    try fileBytes.write(to: fileURL, options: .atomic)

    let relPath = "classroom_photos/enrolments/\(referenceId)/\(filename)"
    let sha = String(repeating: "a", count: 64)
    try executeVaultSQL(
        [
            "UPDATE students SET face_consent = 1 WHERE id = '\(studentId)';",
            """
            INSERT INTO face_references (
                id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
                enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
            ) VALUES (
                '\(referenceId)', '\(studentId)', NULL, '\(relPath)', '\(sha)',
                \(fileBytes.count), 0.15, 0.15, 0.30, 0.30, '2026-10-15T08:00:00Z'
            );
            """,
        ],
        vaultURL: vaultURL
    )
}

private nonisolated func countSQLiteRows(dbURL: URL, sql: String) throws -> Int {
    var db: OpaquePointer?
    guard sqlite3_open_v2(dbURL.path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK, let db else {
        throw NSError(domain: "FaceAnalysisStoreTests", code: 2)
    }
    defer { sqlite3_close(db) }
    var stmt: OpaquePointer?
    guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
        throw NSError(domain: "FaceAnalysisStoreTests", code: 3)
    }
    defer { sqlite3_finalize(stmt) }
    guard sqlite3_step(stmt) == SQLITE_ROW else { return 0 }
    return Int(sqlite3_column_int64(stmt, 0))
}

// MARK: - Swift Testing Suite

@MainActor
@Suite("iPhone CoreML Background Analysis, Chips, Review Banner & Post-Sync Purge")
struct FaceAnalysisStoreTests {
    @Test("Strictly gates analysis on consent + references and never runs eager full-Vault launch scans")
    func consentAndReferenceGatingAndNoEagerLaunchScan() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-gating")
        defer { tempDir.cleanup() }

        let inference = ScriptedFaceInferenceExecutor()
        let monitor = StubPowerThermalMonitor()
        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let env = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: StubOperateSyncGateway(),
            geminiTransport: StubOperateGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            faceInference: inference,
            powerThermalMonitor: monitor,
            todayOverride: "2026-10-15"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        let client = try #require(env.client)
        let photosStore = try #require(env.classPhotosStore)
        let faceStore = try #require(env.faceAnalysisStore)

        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")
        let activity = try await photosStore.createPhotoActivity(name: "Leaf Rubbings", category: .art)
        _ = try await photosStore.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [StagedPhotoPayload(filename: "p1.jpg", data: Data("img-1".utf8))]
        )

        // 0 consented students -> zero inference on boot, import, or opening the Activity.
        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)
        #expect(inference.photoCallFilenames.isEmpty)
        #expect(inference.enrolmentCallFilenames.isEmpty)
        #expect(faceStore.evaluation(for: activity.id)?.isAnalysisEligible == false)

        // Enable consent WITHOUT any references -> still gated!
        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        try executeVaultSQL(["UPDATE students SET face_consent = 1 WHERE id = '\(maya.studentId)';"], vaultURL: client.vaultURL)
        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)
        #expect(inference.photoCallFilenames.isEmpty)
        #expect(faceStore.evaluation(for: activity.id)?.isAnalysisEligible == false)
    }

    @Test("Resumable local_face_jobs checkpointing on pause/resume and clean unreadable-image skip")
    func resumableCheckpointingAndUnreadableImageSkip() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-resumable")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Owls",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let photosStore = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")
        let activity = try await photosStore.createPhotoActivity(name: "Nature Walk", category: .ib)
        let photos = try await photosStore.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [
                StagedPhotoPayload(filename: "photo_1.jpg", data: Data("p1".utf8)),
                StagedPhotoPayload(filename: "photo_2_corrupt.jpg", data: Data("corrupt".utf8)),
                StagedPhotoPayload(filename: "photo_3.jpg", data: Data("p3".utf8)),
            ]
        )

        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "enrol-maya-1",
            filename: "maya_ref.jpg",
            fileBytes: Data("maya-ref".utf8)
        )

        let mayaEmb = unitEmbedding(axis: 0)
        let inference = ScriptedFaceInferenceExecutor()
        let monitor = StubPowerThermalMonitor()
        let faceStore = FaceAnalysisStore(
            client: client,
            inference: inference,
            powerThermalMonitor: monitor,
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        inference.setEnrolmentHandler(filename: "maya_ref.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 800,
                imageHeight: 800,
                faces: [makeDetectedFace(embedding: mayaEmb)]
            )
        }
        inference.setPhotoHandler(filename: "photo_1.jpg") { _ in
            // Flip to Low Power mid-batch right after photo_1 completes so the runner checkpoints
            // photo_1 as the cursor and pauses BEFORE processing photo_2_corrupt!
            monitor.setSnapshot(DevicePowerThermalSnapshot(isLowPowerModeEnabled: true, thermalState: .nominal))
            return FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: unitEmbedding(axis: 0, secondary: (5, 0.25)))]
            )
        }
        inference.setPhotoHandler(filename: "photo_2_corrupt.jpg") { _ in
            throw FaceCoreMLError.unreadableImage(code: .corruptImage, message: "Truncated JPEG stream")
        }
        inference.setPhotoHandler(filename: "photo_3.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: unitEmbedding(axis: 0, secondary: (6, 0.25)))]
            )
        }

        // First run processes photo_1, then auto-pauses due to Low Power Mode with checkpointed cursor.
        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)

        let pausedEval = try #require(faceStore.evaluation(for: activity.id))
        #expect(pausedEval.jobProgress.analysedPhotos == 1)
        #expect(pausedEval.jobProgress.pendingPhotos == 2)
        #expect(pausedEval.jobProgress.job?.status == .paused)
        #expect(pausedEval.jobProgress.job?.cursorPhotoId == photos[0].id)
        if case .pausedBySystem(let reason, let completed, let total) = faceStore.phase(for: activity.id) {
            #expect(reason == "battery")
            #expect(completed == 1)
            #expect(total == 3)
        } else {
            Issue.record("Expected pausedBySystem phase, got \(faceStore.phase(for: activity.id))")
        }

        // Manual Resume continues from cursor even while Low Power Mode is still enabled, skips
        // unreadable photo_2_corrupt cleanly, and finishes photo_3 without re-running photo_1!
        await faceStore.resumeAnalysis(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)

        let finalEval = try #require(faceStore.evaluation(for: activity.id))
        #expect(finalEval.jobProgress.analysedPhotos == 2)
        #expect(finalEval.jobProgress.unreadablePhotos == 1)
        #expect(finalEval.jobProgress.pendingPhotos == 0)
        #expect(finalEval.jobProgress.job?.status == .completed)
        #expect(faceStore.phase(for: activity.id) == .completed)
        #expect(inference.photoCallFilenames == ["photo_1.jpg", "photo_2_corrupt.jpg", "photo_3.jpg"])
        #expect(finalEval.suggestions.count == 2)
    }

    @Test("Auto-pauses immediately under .serious thermal pressure before running inference")
    func thermalSeriousAutoPauseBeforeInference() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-thermal")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Robins",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let photosStore = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")
        let activity = try await photosStore.createPhotoActivity(name: "Playground")
        _ = try await photosStore.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [StagedPhotoPayload(filename: "sun.jpg", data: Data("img".utf8))]
        )

        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "enrol-maya-t",
            filename: "maya_t.jpg",
            fileBytes: Data("ref".utf8)
        )

        let inference = ScriptedFaceInferenceExecutor()
        let monitor = StubPowerThermalMonitor(
            initial: DevicePowerThermalSnapshot(isLowPowerModeEnabled: false, thermalState: .serious)
        )
        let faceStore = FaceAnalysisStore(
            client: client,
            inference: inference,
            powerThermalMonitor: monitor,
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)

        #expect(inference.enrolmentCallFilenames.isEmpty)
        #expect(inference.photoCallFilenames.isEmpty)
        if case .pausedBySystem(let reason, _, _) = faceStore.phase(for: activity.id) {
            #expect(reason == "thermal")
        } else {
            Issue.record("Expected thermal pausedBySystem, got \(faceStore.phase(for: activity.id))")
        }
    }

    @Test("One-tap Name ✓ acceptance never raises manual photo_count, and × reject / Not listed / Dismiss persist in sync tables")
    func acceptChipWithoutBumpingManualCountAndIoURejectionsDismissals() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-chips-review")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Foxes",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park", "Zoe Lin"]
            )
        )
        let photosStore = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")
        let activity = try await photosStore.createPhotoActivity(name: "Painting", category: .art)
        let photos = try await photosStore.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [
                StagedPhotoPayload(filename: "clear_maya.jpg", data: Data("p1".utf8)),
                StagedPhotoPayload(filename: "reject_leo.jpg", data: Data("p2".utf8)),
                StagedPhotoPayload(filename: "review_not_listed.jpg", data: Data("p3".utf8)),
                StagedPhotoPayload(filename: "review_dismiss.jpg", data: Data("p4".utf8)),
            ]
        )

        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(detail.roster.first(where: { $0.shortName == "Leo" }))
        let zoe = try #require(detail.roster.first(where: { $0.shortName == "Zoe" }))

        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "ref-maya",
            filename: "ref_maya.jpg",
            fileBytes: Data("m".utf8)
        )
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: leo.studentId,
            referenceId: "ref-leo",
            filename: "ref_leo.jpg",
            fileBytes: Data("l".utf8)
        )

        let mayaEmb = unitEmbedding(axis: 0)
        let leoEmb = unitEmbedding(axis: 1)
        let ambiguousEmb = unitEmbedding(axis: 0, secondary: (1, 0.92))

        let inference = ScriptedFaceInferenceExecutor()
        inference.setEnrolmentHandler(filename: "ref_maya.jpg") { _ in
            FaceInferenceOutput(modelId: FaceModelConstants.modelId, imageWidth: 500, imageHeight: 500, faces: [makeDetectedFace(embedding: mayaEmb)])
        }
        inference.setEnrolmentHandler(filename: "ref_leo.jpg") { _ in
            FaceInferenceOutput(modelId: FaceModelConstants.modelId, imageWidth: 500, imageHeight: 500, faces: [makeDetectedFace(embedding: leoEmb)])
        }
        inference.setPhotoHandler(filename: "clear_maya.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: unitEmbedding(axis: 0, secondary: (4, 0.28)))]
            )
        }
        inference.setPhotoHandler(filename: "reject_leo.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: unitEmbedding(axis: 1, secondary: (5, 0.20)))]
            )
        }
        inference.setPhotoHandler(filename: "review_not_listed.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: ambiguousEmb)]
            )
        }
        inference.setPhotoHandler(filename: "review_dismiss.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: ambiguousEmb)]
            )
        }

        let faceStore = FaceAnalysisStore(
            client: client,
            inference: inference,
            powerThermalMonitor: StubPowerThermalMonitor(),
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)

        // 1. Accept Maya's Name ✓ chip -> records FaceChip provenance, appends quality-gated ref,
        //    and NEVER bumps manual photo_count!
        let mayaChip = try #require(
            faceStore.suggestionsByPhoto(for: activity.id)[photos[0].id]?.first
        )
        #expect(mayaChip.studentId == maya.studentId)
        let acceptResult = try await faceStore.acceptSuggestion(mayaChip, activityId: activity.id)
        #expect(acceptResult.appendedReferenceId != nil)
        #expect(acceptResult.photo.tags.first?.source == .faceChip)
        #expect(acceptResult.photo.tags.first?.faceBox != nil)

        // Wait if reference admission triggered an incremental re-analysis.
        await faceStore.waitForIdle(activityId: activity.id)

        let detailAfterAccept = try await client.photoActivityDetail(activityId: activity.id)
        let mayaAfter = try #require(detailAfterAccept.roster.first(where: { $0.studentId == maya.studentId }))
        #expect(mayaAfter.photoCount == 0)
        #expect(mayaAfter.taggedPhotoCount == 1)

        // 2. Reject Leo's chip via × -> persisted in face_rejections and never re-suggested.
        let leoChip = try #require(
            faceStore.suggestionsByPhoto(for: activity.id)[photos[1].id]?.first
        )
        try await faceStore.rejectSuggestion(leoChip, activityId: activity.id)
        #expect(faceStore.suggestionsByPhoto(for: activity.id)[photos[1].id]?.isEmpty ?? true)

        // 3. Resolve Review item 1 via "Not listed" picking Zoe -> tags Zoe without bumping count
        //    and rejects Maya & Leo for that box.
        let review1 = try #require(
            faceStore.reviewQueue(for: activity.id).first(where: { $0.photoId == photos[2].id })
        )
        try await faceStore.resolveReviewNotListed(
            review1,
            pickedStudentId: zoe.studentId,
            activityId: activity.id
        )
        let detailAfterZoe = try await client.photoActivityDetail(activityId: activity.id)
        let zoeAfter = try #require(detailAfterZoe.roster.first(where: { $0.studentId == zoe.studentId }))
        #expect(zoeAfter.photoCount == 0)
        #expect(zoeAfter.taggedPhotoCount == 1)

        // 4. Dismiss Review item 2 -> persisted in face_dismissals and never returns after reload.
        let review2 = try #require(
            faceStore.reviewQueue(for: activity.id).first(where: { $0.photoId == photos[3].id })
        )
        try await faceStore.dismissReviewItem(review2, activityId: activity.id)
        #expect(faceStore.reviewQueue(for: activity.id).isEmpty)

        // Verify synced tables hold the rejections (1 from × + 2 from Not listed = 3) and 1 dismissal.
        let rejectionCount = try countSQLiteRows(
            dbURL: storage.vaultDatabaseURL,
            sql: "SELECT COUNT(*) FROM face_rejections;"
        )
        let dismissalCount = try countSQLiteRows(
            dbURL: storage.vaultDatabaseURL,
            sql: "SELECT COUNT(*) FROM face_dismissals;"
        )
        #expect(rejectionCount == 3)
        #expect(dismissalCount == 1)

        // Reload Vault + FaceCache cleanly and verify dismissed/rejected faces stay gone.
        try await client.reloadVault()
        let reloadedEval = try #require(await faceStore.loadEvaluation(activityId: activity.id))
        #expect(reloadedEval.suggestions.isEmpty)
        #expect(reloadedEval.reviewQueue.isEmpty)
    }

    @Test("SyncStore sync completion automatically invokes reconcile_face_cache and purges revoked/forgotten student vectors")
    func postSyncCompletionPurgesRevokedStudentFaceCacheVectors() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-post-sync-purge")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let keychain = StubOperateKeychainStore()
        let inference = ScriptedFaceInferenceExecutor()
        let monitor = StubPowerThermalMonitor()

        // Pre-seed paired Mac credentials so SyncStore.syncNow() runs cleanly.
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-placeholder",
                deviceId: "iphone-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "aa:bb",
                bearerToken: "secret",
                lastKnownHost: "192.168.1.10",
                lastKnownPort: 8443
            )
        )

        let mayaIdBox = OSAllocatedUnfairLock<String>(initialState: "")
        let gateway = MutatingSyncPeerGateway { activeClient in
            let mayaId = mayaIdBox.withLock { $0 }
            // Simulate MacBook running Forget face data + revoking face_consent for Maya during sync.
            try executeVaultSQL(
                [
                    "DELETE FROM face_references WHERE student_id = '\(mayaId)';",
                    "UPDATE students SET face_consent = 0 WHERE id = '\(mayaId)';",
                ],
                vaultURL: activeClient.vaultURL
            )
        }

        let env = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: keychain,
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: gateway,
            geminiTransport: StubOperateGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            faceInference: inference,
            powerThermalMonitor: monitor,
            todayOverride: "2026-10-15"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        let client = try #require(env.client)
        let photosStore = try #require(env.classPhotosStore)
        let faceStore = try #require(env.faceAnalysisStore)
        let syncStore = try #require(env.syncStore)

        // Update paired credentials with real vaultId.
        let realVaultId = try await client.syncStatus().vaultId
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: realVaultId,
                deviceId: "iphone-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "aa:bb",
                bearerToken: "secret",
                lastKnownHost: "192.168.1.10",
                lastKnownPort: 8443
            )
        )
        await syncStore.refreshLocalState()

        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Sync",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")
        let activity = try await photosStore.createPhotoActivity(name: "Circle Time")
        _ = try await photosStore.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [StagedPhotoPayload(filename: "maya_circle.jpg", data: Data("img".utf8))]
        )

        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(detail.roster.first(where: { $0.shortName == "Leo" }))
        mayaIdBox.withLock { $0 = maya.studentId }

        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "ref-maya-sync",
            filename: "ref_maya_sync.jpg",
            fileBytes: Data("m".utf8)
        )
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: leo.studentId,
            referenceId: "ref-leo-sync",
            filename: "ref_leo_sync.jpg",
            fileBytes: Data("l".utf8)
        )

        let mayaEmb = unitEmbedding(axis: 0)
        let leoEmb = unitEmbedding(axis: 1)
        inference.setEnrolmentHandler(filename: "ref_maya_sync.jpg") { _ in
            FaceInferenceOutput(modelId: FaceModelConstants.modelId, imageWidth: 500, imageHeight: 500, faces: [makeDetectedFace(embedding: mayaEmb)])
        }
        inference.setEnrolmentHandler(filename: "ref_leo_sync.jpg") { _ in
            FaceInferenceOutput(modelId: FaceModelConstants.modelId, imageWidth: 500, imageHeight: 500, faces: [makeDetectedFace(embedding: leoEmb)])
        }
        inference.setPhotoHandler(filename: "maya_circle.jpg") { _ in
            FaceInferenceOutput(modelId: FaceModelConstants.modelId, imageWidth: 1000, imageHeight: 1000, faces: [makeDetectedFace(embedding: mayaEmb)])
        }

        // Run local analysis -> Maya has a cached enrolment embedding + cached photo face + clear chip.
        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)
        #expect(faceStore.evaluation(for: activity.id)?.suggestions.count == 1)
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_enrolment_embeddings WHERE student_id = '\(maya.studentId)';"
            ) == 1
        )
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_photo_faces;"
            ) == 1
        )

        // Execute SyncStore.syncNow() -> post-sync reconcile_face_cache purges Maya immediately!
        await syncStore.syncNow()
        await env.refreshAllOpenStores()

        let reconcile = try #require(syncStore.lastFaceCacheReconcile)
        #expect(reconcile.purgedStudentIds.contains(maya.studentId))
        #expect(reconcile.deletedEnrolmentEmbeddingCount >= 1)
        #expect(reconcile.deletedPhotoFaceCount >= 1)

        // Verify Maya has zero local vectors left while Leo's enrolment embedding remains intact.
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_enrolment_embeddings WHERE student_id = '\(maya.studentId)';"
            ) == 0
        )
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_photo_faces;"
            ) == 0
        )
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_enrolment_embeddings WHERE student_id = '\(leo.studentId)';"
            ) == 1
        )
        #expect(faceStore.evaluation(for: activity.id)?.suggestions.isEmpty == true)
    }

    @Test("Real in-process CubbyFaceCoreML engine matches real fixture portraits into Name ✓ suggestions")
    func realCoreMLEngineEndToEndWithFixturePortraits() async throws {
        let fixturesDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // CubbyAppCoreTests
            .deletingLastPathComponent() // Tests
            .appendingPathComponent("CubbyFaceCoreMLTests", isDirectory: true)
            .appendingPathComponent("Fixtures", isDirectory: true)
        let personA1 = fixturesDir.appendingPathComponent("person_a_1.jpg")
        let personA2 = fixturesDir.appendingPathComponent("person_a_2.jpg")
        let personB1 = fixturesDir.appendingPathComponent("person_b_1.jpg")

        try #require(FileManager.default.fileExists(atPath: personA1.path))
        try #require(FileManager.default.fileExists(atPath: personA2.path))
        try #require(FileManager.default.fileExists(atPath: personB1.path))

        let tempDir = try OperateTestTempDir(prefix: "cubby-face-real-coreml")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Real ML",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        let photosStore = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")
        let activity = try await photosStore.createPhotoActivity(name: "Portrait Day")
        let imported = try await photosStore.importStagedPhotoFiles(
            activityId: activity.id,
            fileURLs: [personA2]
        )
        #expect(imported.count == 1)

        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(detail.roster.first(where: { $0.shortName == "Leo" }))

        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "real-ref-maya",
            filename: "person_a_1.jpg",
            fileBytes: try Data(contentsOf: personA1)
        )
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: leo.studentId,
            referenceId: "real-ref-leo",
            filename: "person_b_1.jpg",
            fileBytes: try Data(contentsOf: personB1)
        )

        let faceStore = FaceAnalysisStore(
            client: client,
            inference: LiveCoreMLFaceInferenceExecutor(),
            powerThermalMonitor: StubPowerThermalMonitor(),
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)

        let eval = try #require(faceStore.evaluation(for: activity.id))
        #expect(eval.jobProgress.analysedPhotos == 1)
        #expect(eval.jobProgress.unreadablePhotos == 0)
        // Real YuNet + SFace CoreML + pure-Rust matcher should identify Maya (person_a_2 matches person_a_1 over person_b_1).
        let matchedMaya = eval.suggestions.contains(where: { $0.studentId == maya.studentId })
            || eval.reviewQueue.contains(where: { $0.candidates.first?.studentId == maya.studentId })
        #expect(matchedMaya)
    }

    @Test("ST-9: attachClient invalidates stale in-flight loadEvaluation and runner callbacks from previous Vault")
    func attachClientIgnoresStaleVaultUpdates() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-client-gen")
        defer { tempDir.cleanup() }

        let storageA = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("VaultA", isDirectory: true)
        )
        let storageB = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("VaultB", isDirectory: true)
        )
        let clientA = try await CubbyClient.openPrivateVault(storage: storageA)
        let clientB = try await CubbyClient.openPrivateVault(storage: storageB)

        _ = try await clientA.createClass(
            CreateMobileClassInput(
                name: "K2 VaultA",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let photosStoreA = ClassPhotosStore(client: clientA, todayOverride: "2026-10-15")
        await photosStoreA.load()
        _ = try await photosStoreA.createSemester(name: "2026–27 Fall")
        let activityA = try await photosStoreA.createPhotoActivity(name: "Old Vault Activity")
        _ = try await photosStoreA.stageAndImportPhotos(
            activityId: activityA.id,
            payloads: [StagedPhotoPayload(filename: "slow_photo.jpg", data: Data("img".utf8))]
        )

        let detailA = try await clientA.photoActivityDetail(activityId: activityA.id)
        let maya = try #require(detailA.roster.first(where: { $0.shortName == "Maya" }))
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: clientA.vaultURL,
            studentId: maya.studentId,
            referenceId: "enrol-maya-st9",
            filename: "maya_st9.jpg",
            fileBytes: Data("maya-ref".utf8)
        )

        let (enteredStream, enteredCont) = AsyncStream<Void>.makeStream()
        let (releaseStream, releaseCont) = AsyncStream<Void>.makeStream()
        let mayaEmb = unitEmbedding(axis: 0)
        let inference = ScriptedFaceInferenceExecutor()
        inference.setEnrolmentHandler(filename: "maya_st9.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 800,
                imageHeight: 800,
                faces: [makeDetectedFace(embedding: mayaEmb)]
            )
        }
        inference.setPhotoHandler(filename: "slow_photo.jpg") { _ in
            enteredCont.yield(())
            enteredCont.finish()
            var it = releaseStream.makeAsyncIterator()
            _ = await it.next()
            return FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: mayaEmb)]
            )
        }

        let faceStore = FaceAnalysisStore(
            client: clientA,
            inference: inference,
            powerThermalMonitor: StubPowerThermalMonitor(),
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        // Start background analysis on Vault A and wait until inference is actively running on Vault A.
        await faceStore.onActivityOpened(activityId: activityA.id)
        var enteredIt = enteredStream.makeAsyncIterator()
        _ = await enteredIt.next()

        // Switch to Vault B while Vault A's background analysis is mid-flight, then release Vault A's inference.
        faceStore.attachClient(clientB)
        releaseCont.yield(())
        releaseCont.finish()

        await faceStore.waitForIdle(activityId: activityA.id)
        #expect(faceStore.evaluation(for: activityA.id) == nil)
        #expect(faceStore.phase(for: activityA.id) == .idle)
        #expect(faceStore.state(for: activityA.id).errorMessage == nil)
    }

    @Test("CoreML gallery hydration skips offloaded photo_id refs cleanly while using enrolments, cached embeddings, and active-semester refs")
    func galleryHydrationSkipsOffloadedPhotoRefsGracefully() async throws {
        let fixturesDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("CubbyFaceCoreMLTests", isDirectory: true)
            .appendingPathComponent("Fixtures", isDirectory: true)
        let personA1 = fixturesDir.appendingPathComponent("person_a_1.jpg")
        let personA2 = fixturesDir.appendingPathComponent("person_a_2.jpg")
        let personB1 = fixturesDir.appendingPathComponent("person_b_1.jpg")

        let tempDir = try OperateTestTempDir(prefix: "cubby-face-offloaded-gallery")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Birch",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        let photosStore = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await photosStore.load()

        let archivedSem = try await photosStore.createSemester(
            name: "2025–26 Fall",
            startDate: "2025-09-01",
            endDate: "2026-01-20"
        )
        let archivedAct = try await photosStore.createPhotoActivity(
            name: "Archived Walk",
            activityDate: "2025-10-10",
            category: .ib
        )
        let archivedImports = try await photosStore.importStagedPhotoFiles(
            activityId: archivedAct.id,
            fileURLs: [personA1, personB1]
        )
        let archivedMayaRefPhoto = archivedImports[0]
        let archivedLeoRefPhoto = archivedImports[1]

        let activeSem = try await photosStore.createSemester(
            name: "2026–27 Fall",
            startDate: "2026-09-01",
            endDate: "2027-01-20"
        )
        await photosStore.selectSemester(id: activeSem.id)

        let activeRefAct = try await photosStore.createPhotoActivity(
            name: "Active Warmup",
            activityDate: "2026-10-05",
            category: .english
        )
        let activeRefImports = try await photosStore.importStagedPhotoFiles(
            activityId: activeRefAct.id,
            fileURLs: [personA2]
        )
        let activeMayaRefPhoto = try #require(activeRefImports.first)

        let targetAct = try await photosStore.createPhotoActivity(
            name: "Painting Studio",
            activityDate: "2026-10-15",
            category: .art
        )
        _ = try await photosStore.importStagedPhotoFiles(
            activityId: targetAct.id,
            fileURLs: [personA2]
        )

        let detail = try await client.photoActivityDetail(activityId: targetAct.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(detail.roster.first(where: { $0.shortName == "Leo" }))

        // Maya has: (1) an enrolment portrait, (2) a cached FaceCache embedding from an archived photo that gets offloaded,
        // (3) an uncached active-semester photo_id ref (with real detected face box).
        // Leo has ONLY an uncached offloaded photo_id ref (no enrolment, no cached embedding).
        let liveEngine = CoreMLFaceEngine()
        let activeRefFace = try #require((try await liveEngine.detectAndEmbedPhoto(at: personA2)).faces.first)

        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "enrol-maya-offload",
            filename: "person_a_1.jpg",
            fileBytes: try Data(contentsOf: personA1)
        )

        try executeVaultSQL(
            [
                "UPDATE students SET face_consent = 1 WHERE id = '\(leo.studentId)';",
                "UPDATE semesters SET archived = 1 WHERE id = '\(archivedSem.id)';",
                """
                INSERT INTO face_references (
                    id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
                    enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
                ) VALUES (
                    'ref-maya-cached-archived', '\(maya.studentId)', '\(archivedMayaRefPhoto.id)',
                    NULL, NULL, NULL, 0.15, 0.15, 0.30, 0.30, '2025-10-10T10:00:00Z'
                );
                """,
                """
                INSERT INTO face_references (
                    id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
                    enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
                ) VALUES (
                    'ref-leo-offloaded', '\(leo.studentId)', '\(archivedLeoRefPhoto.id)',
                    NULL, NULL, NULL, 0.15, 0.15, 0.30, 0.30, '2025-10-10T10:00:00Z'
                );
                """,
                """
                INSERT INTO face_references (
                    id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
                    enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
                ) VALUES (
                    'ref-maya-active', '\(maya.studentId)', '\(activeMayaRefPhoto.id)',
                    NULL, NULL, NULL, \(activeRefFace.faceBox.x), \(activeRefFace.faceBox.y), \(activeRefFace.faceBox.w), \(activeRefFace.faceBox.h), '2026-10-05T10:00:00Z'
                );
                """,
                """
                INSERT INTO sync_peers (
                    peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at
                ) VALUES (
                    'mac-1', 'MacBook Pro', 0, COALESCE((SELECT MAX(seq) FROM sync_outbox), 0),
                    '2026-10-15T09:00:00Z', '2026-10-15T09:00:00Z'
                );
                """,
            ],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()

        let cachedArchivedVec = unitEmbedding(axis: 1)
        try await client.recordPhotoFaceAnalysis(
            photoId: archivedMayaRefPhoto.id,
            modelId: FaceModelConstants.modelId,
            faces: [
                MobileDetectedFaceInput(
                    faceBox: MobileNormalizedFaceBox(x: 0.15, y: 0.15, w: 0.30, h: 0.30),
                    pixelWidth: 200,
                    score: 0.94,
                    sharpness: 82.0,
                    frontal: true,
                    embedding: cachedArchivedVec
                ),
            ]
        )

        // Offload archived semester photos from disk.
        let offloadRes = try await client.offloadArchivedSemesterPhotos(semesterId: archivedSem.id)
        #expect(offloadRes.offloadedPhotoCount == 2)

        // Run real CubbyFaceCoreML analysis on targetAct -> must skip offloaded refs without failing/stalling,
        // while hydrating Maya's enrolment + active-semester photo ref and keeping cached FaceCache embedding.
        let faceStore = FaceAnalysisStore(
            client: client,
            inference: LiveCoreMLFaceInferenceExecutor(engine: liveEngine),
            powerThermalMonitor: StubPowerThermalMonitor(),
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        await faceStore.onActivityOpened(activityId: targetAct.id)
        await faceStore.waitForIdle(activityId: targetAct.id)

        let eval = try #require(faceStore.evaluation(for: targetAct.id))
        #expect(faceStore.phase(for: targetAct.id) == .completed)
        #expect(eval.jobProgress.analysedPhotos == 1)
        #expect(eval.jobProgress.unreadablePhotos == 0)
        // Enrolment + active-semester photo ref were hydrated, cached archived ref stayed usable,
        // and Maya matches cleanly without stalling on Leo's offloaded ref.
        let matchedMaya = eval.suggestions.contains(where: { $0.studentId == maya.studentId })
            || eval.reviewQueue.contains(where: { $0.candidates.contains(where: { $0.studentId == maya.studentId }) })
        #expect(matchedMaya)
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_enrolment_embeddings WHERE student_id = '\(maya.studentId)';"
            ) == 1
        )
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_photo_faces WHERE photo_id = '\(archivedMayaRefPhoto.id)';"
            ) == 1
        )
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_photo_faces WHERE photo_id = '\(activeMayaRefPhoto.id)';"
            ) >= 1
        )
        // Leo's offloaded ref was never marked unreadable in FaceCache.
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_photo_state WHERE photo_id = '\(archivedLeoRefPhoto.id)';"
            ) == 0
        )
    }

    @Test("Background runner skips photo_id reference offloaded mid-hydration without marking it unreadable")
    func runnerSkipsReferenceOffloadedMidHydrationWithoutMarkingUnreadable() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-face-race-offload")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Elm",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let photosStore = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await photosStore.load()
        _ = try await photosStore.createSemester(name: "2026–27 Fall")

        let refAct = try await photosStore.createPhotoActivity(name: "Ref Source")
        let refImports = try await photosStore.stageAndImportPhotos(
            activityId: refAct.id,
            payloads: [StagedPhotoPayload(filename: "ref_photo_race.jpg", data: Data("ref-bytes".utf8))]
        )
        let refPhoto = try #require(refImports.first)

        let targetAct = try await photosStore.createPhotoActivity(name: "Target Shoot")
        _ = try await photosStore.stageAndImportPhotos(
            activityId: targetAct.id,
            payloads: [StagedPhotoPayload(filename: "target_shot.jpg", data: Data("target-bytes".utf8))]
        )

        let detail = try await client.photoActivityDetail(activityId: targetAct.id)
        let maya = try #require(detail.roster.first)
        try seedConsentedStudentWithEnrolmentFile(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "enrol-maya-race",
            filename: "maya_enrol_race.jpg",
            fileBytes: Data("enrol-bytes".utf8)
        )
        try executeVaultSQL(
            [
                """
                INSERT INTO face_references (
                    id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
                    enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
                ) VALUES (
                    'ref-photo-race', '\(maya.studentId)', '\(refPhoto.id)',
                    NULL, NULL, NULL, 0.15, 0.15, 0.30, 0.30, '2026-10-15T08:30:00Z'
                );
                """,
            ],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()

        let refPhotoPath = try #require(refPhoto.localFilePath)
        let mayaEmb = unitEmbedding(axis: 0)
        let inference = ScriptedFaceInferenceExecutor()
        inference.setEnrolmentHandler(filename: "maya_enrol_race.jpg") { _ in
            // Simulate concurrent offload removing the photo_id reference file mid-hydration!
            try? FileManager.default.removeItem(atPath: refPhotoPath)
            return FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 800,
                imageHeight: 800,
                faces: [makeDetectedFace(embedding: mayaEmb)]
            )
        }
        inference.setPhotoHandler(filename: "target_shot.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [makeDetectedFace(embedding: mayaEmb)]
            )
        }

        let faceStore = FaceAnalysisStore(
            client: client,
            inference: inference,
            powerThermalMonitor: StubPowerThermalMonitor(),
            uiThrottleInterval: .zero
        )
        defer { faceStore.stopObserving() }

        await faceStore.onActivityOpened(activityId: targetAct.id)
        await faceStore.waitForIdle(activityId: targetAct.id)

        let eval = try #require(faceStore.evaluation(for: targetAct.id))
        #expect(faceStore.phase(for: targetAct.id) == .completed)
        #expect(eval.jobProgress.analysedPhotos == 1)
        #expect(eval.suggestions.count == 1)
        // Must NOT have called detectAndEmbedPhoto on the offloaded reference or marked it unreadable.
        #expect(!inference.photoCallFilenames.contains("ref_photo_race.jpg"))
        #expect(
            try countSQLiteRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_photo_state WHERE photo_id = '\(refPhoto.id)';"
            ) == 0
        )
    }
}
