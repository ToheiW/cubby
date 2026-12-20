import CubbyAppCore
import CubbyClient
import CubbyFaceCoreML
import CubbySync
import Foundation
import os
import SQLite3
import Testing

// MARK: - Minimal Thin Test Doubles (ML & Power/Thermal Seams Only)

private nonisolated final class ControllerStubPowerThermalMonitor: DevicePowerThermalMonitor, Sendable {
    func currentSnapshot() -> DevicePowerThermalSnapshot {
        DevicePowerThermalSnapshot()
    }

    func snapshotsStream() -> AsyncStream<DevicePowerThermalSnapshot> {
        AsyncStream { continuation in
            continuation.yield(DevicePowerThermalSnapshot())
            continuation.finish()
        }
    }
}

private nonisolated final class ControllerScriptedFaceInference: FaceInferenceExecutor, Sendable {
    typealias Handler = @Sendable (URL) async throws -> FaceInferenceOutput

    private struct State: Sendable {
        var photoHandlersByFilename: [String: Handler] = [:]
        var enrolmentHandlersByFilename: [String: Handler] = [:]
    }

    let modelId: String
    private let state = OSAllocatedUnfairLock<State>(initialState: State())

    init(modelId: String = FaceModelConstants.modelId) {
        self.modelId = modelId
    }

    func setPhotoHandler(filename: String, _ handler: @escaping Handler) {
        state.withLock { $0.photoHandlersByFilename[filename] = handler }
    }

    func setEnrolmentHandler(filename: String, _ handler: @escaping Handler) {
        state.withLock { $0.enrolmentHandlersByFilename[filename] = handler }
    }

    func detectAndEmbedPhoto(at imageURL: URL) async throws -> FaceInferenceOutput {
        let handler = state.withLock { $0.photoHandlersByFilename[imageURL.lastPathComponent] }
        if let handler {
            return try await handler(imageURL)
        }
        return FaceInferenceOutput(modelId: modelId, imageWidth: 1000, imageHeight: 1000, faces: [])
    }

    func detectAndEmbedEnrolment(at imageURL: URL) async throws -> FaceInferenceOutput {
        let handler = state.withLock { $0.enrolmentHandlersByFilename[imageURL.lastPathComponent] }
        if let handler {
            return try await handler(imageURL)
        }
        return FaceInferenceOutput(modelId: modelId, imageWidth: 1000, imageHeight: 1000, faces: [])
    }
}

private nonisolated func ctrlUnitEmbedding(axis: Int, secondary: (Int, Float)? = nil) -> [Float] {
    var vec = [Float](repeating: 0.0, count: FaceModelConstants.embeddingDim)
    vec[axis] = 1.0
    if let (idx, weight) = secondary {
        vec[idx] = weight
    }
    return FaceGeometry.l2Normalize(vec) ?? vec
}

private nonisolated func ctrlDetectedFace(
    box: CubbyFaceCoreML.NormalizedFaceBox = .init(x: 0.15, y: 0.15, w: 0.30, h: 0.30),
    embedding: [Float]
) -> DetectedFaceResult {
    DetectedFaceResult(
        faceBox: box,
        pixelWidth: 200,
        pixelHeight: 200,
        score: 0.94,
        sharpness: 82.0,
        frontal: true,
        landmarks: [[0.25, 0.25], [0.35, 0.25], [0.30, 0.32], [0.26, 0.38], [0.34, 0.38]],
        embedding: embedding
    )
}

private nonisolated func ctrlExecuteSQL(_ statements: [String], dbURL: URL) throws {
    var db: OpaquePointer?
    guard sqlite3_open(dbURL.path, &db) == SQLITE_OK, let db else {
        throw NSError(domain: "PhotoActivityControllerTests", code: 1)
    }
    defer { sqlite3_close(db) }

    for sql in statements {
        var errMsg: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
        if rc != SQLITE_OK {
            let message = errMsg.map { String(cString: $0) } ?? "SQLite error \(rc)"
            sqlite3_free(errMsg)
            throw NSError(
                domain: "PhotoActivityControllerTests",
                code: Int(rc),
                userInfo: [NSLocalizedDescriptionKey: message]
            )
        }
    }
}

private nonisolated func ctrlCountRows(dbURL: URL, sql: String) throws -> Int {
    var db: OpaquePointer?
    guard sqlite3_open_v2(dbURL.path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK, let db else {
        throw NSError(domain: "PhotoActivityControllerTests", code: 2)
    }
    defer { sqlite3_close(db) }

    var stmt: OpaquePointer?
    guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
        throw NSError(domain: "PhotoActivityControllerTests", code: 3)
    }
    defer { sqlite3_finalize(stmt) }
    guard sqlite3_step(stmt) == SQLITE_ROW else { return 0 }
    return Int(sqlite3_column_int64(stmt, 0))
}

private nonisolated func ctrlSeedEnrolment(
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
    try fileBytes.write(to: enrolDir.appendingPathComponent(filename), options: .atomic)

    let relPath = "classroom_photos/enrolments/\(referenceId)/\(filename)"
    let sha = String(repeating: "b", count: 64)
    try ctrlExecuteSQL(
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
        dbURL: vaultURL.appendingPathComponent("vault.db")
    )
}

// MARK: - Rust-Backed PhotoActivityController Tests

@MainActor
@Suite("PhotoActivityController Rust-Backed Workflows")
struct PhotoActivityControllerTests {
    private func makeFixture(
        prefix: String,
        studentNames: [String] = ["Maya Chen", "Leo Park"]
    ) async throws -> (
        tempDir: OperateTestTempDir,
        client: CubbyClient,
        store: ClassPhotosStore,
        faceStore: FaceAnalysisStore,
        inference: ControllerScriptedFaceInference,
        activity: MobilePhotoActivitySummary,
        otherActivity: MobilePhotoActivitySummary
    ) {
        let tempDir = try OperateTestTempDir(prefix: prefix)
        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: studentNames
            )
        )
        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()
        _ = try await store.createSemester(
            name: "2026–27 Fall",
            startDate: "2026-09-01",
            endDate: "2027-01-20"
        )
        let activity = try await store.createPhotoActivity(
            name: "Clay Bowls",
            activityDate: "2026-10-15",
            category: .art
        )
        let otherActivity = try await store.createPhotoActivity(
            name: "Story Circle",
            activityDate: "2026-10-16",
            category: .english
        )
        let inference = ControllerScriptedFaceInference()
        let faceStore = FaceAnalysisStore(
            client: client,
            inference: inference,
            powerThermalMonitor: ControllerStubPowerThermalMonitor(),
            uiThrottleInterval: .zero
        )
        return (tempDir, client, store, faceStore, inference, activity, otherActivity)
    }

    @Test("Single-pass loading and mutations skip redundant store.refreshRevision reloads")
    func singlePassLoadingAndNoDoubleReload() async throws {
        let fx = try await makeFixture(prefix: "cubby-ctrl-single-pass")
        defer { fx.tempDir.cleanup() }

        _ = try await fx.store.stageAndImportPhotos(
            activityId: fx.activity.id,
            payloads: [
                StagedPhotoPayload(filename: "p1.jpg", data: Data("img-1".utf8)),
                StagedPhotoPayload(filename: "p2.jpg", data: Data("img-2".utf8)),
            ]
        )

        let controller = PhotoActivityController(
            activitySummary: fx.activity,
            store: fx.store,
            faceAnalysisStore: fx.faceStore
        )

        await controller.onAppear()
        #expect(controller.detailLoadCount == 1)
        #expect(controller.allPhotos.count == 2)

        // Repeating the already-seen store revision is a no-op.
        await controller.handleStoreRevisionChanged(fx.store.refreshRevision)
        #expect(controller.detailLoadCount == 1)

        // Manual tag mutation performs exactly one detail reload (no double reload on store.refreshRevision).
        let maya = try #require(controller.roster.first(where: { $0.shortName == "Maya" }))
        let p1 = try #require(controller.allPhotos.first)
        let tagged = await controller.toggleManualTag(photo: p1, student: maya, currentlyTagged: false)
        #expect(tagged)
        #expect(controller.detailLoadCount == 2)
        await controller.handleStoreRevisionChanged(fx.store.refreshRevision)
        #expect(controller.detailLoadCount == 2)

        // External refresh (e.g. from sync or another sheet) DOES trigger a single reload.
        await fx.store.refresh()
        await controller.handleStoreRevisionChanged(fx.store.refreshRevision)
        #expect(controller.detailLoadCount == 3)
    }

    @Test("Concurrent store revision during mutation or import triggers a catch-up reload")
    func concurrentStoreRevisionDuringMutationOrImportTriggersCatchUpReload() async throws {
        let fx = try await makeFixture(prefix: "cubby-ctrl-concurrent-rev")
        defer { fx.tempDir.cleanup() }

        _ = try await fx.store.stageAndImportPhotos(
            activityId: fx.activity.id,
            payloads: [
                StagedPhotoPayload(filename: "p1.jpg", data: Data("img-1".utf8)),
                StagedPhotoPayload(filename: "p2.jpg", data: Data("img-2".utf8)),
            ]
        )

        let controller = PhotoActivityController(
            activitySummary: fx.activity,
            store: fx.store,
            faceAnalysisStore: fx.faceStore
        )
        await controller.onAppear()
        #expect(controller.detailLoadCount == 1)

        let maya = try #require(controller.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(controller.roster.first(where: { $0.shortName == "Leo" }))
        let p1 = try #require(controller.allPhotos.first)
        let p2 = try #require(controller.allPhotos.last)

        // 1. Store revision arriving while importing is deferred until import ends, then catches up.
        controller.setImportProgress(.init(completed: 0, total: 1))
        _ = try await fx.client.setClassroomPhotoTag(
            photoId: p2.id,
            studentId: leo.studentId,
            tagged: true
        )
        await fx.store.refresh()
        await controller.handleStoreRevisionChanged(fx.store.refreshRevision)
        #expect(controller.detailLoadCount == 1)
        #expect(controller.photosById[p2.id]?.tags.contains(where: { $0.studentId == leo.studentId }) == false)

        controller.setImportProgress(nil)
        for _ in 0..<200 where controller.detailLoadCount < 2 {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(controller.detailLoadCount == 2)
        #expect(controller.photosById[p2.id]?.tags.contains(where: { $0.studentId == leo.studentId }) == true)

        // 2. Normal mutation with no concurrent revision still performs exactly 1 reload.
        let taggedNormal = await controller.toggleManualTag(photo: p1, student: maya, currentlyTagged: false)
        #expect(taggedNormal)
        #expect(controller.detailLoadCount == 3)
        await controller.handleStoreRevisionChanged(fx.store.refreshRevision)
        #expect(controller.detailLoadCount == 3)

        // 3. External sync arriving while a mutation is in flight is never silently dropped.
        var externalSyncTask: Task<Void, Never>?
        fx.store.onVaultDidMutate = {
            fx.store.onVaultDidMutate = nil
            externalSyncTask = Task { @MainActor in
                _ = try? await fx.client.setClassroomPhotoTag(
                    photoId: p2.id,
                    studentId: leo.studentId,
                    tagged: false
                )
                await fx.store.refresh()
                await controller.handleStoreRevisionChanged(fx.store.refreshRevision)
            }
        }
        let taggedWithConcurrentSync = await controller.toggleManualTag(
            photo: p1,
            student: maya,
            currentlyTagged: true
        )
        #expect(taggedWithConcurrentSync)
        await externalSyncTask?.value
        for _ in 0..<200 where controller.photosById[p2.id]?.tags.contains(where: { $0.studentId == leo.studentId }) == true {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(controller.photosById[p1.id]?.tags.contains(where: { $0.studentId == maya.studentId }) == false)
        #expect(controller.photosById[p2.id]?.tags.contains(where: { $0.studentId == leo.studentId }) == false)
        #expect(controller.detailLoadCount >= 4)
    }

    @Test("Manual tag, 4th-photo report confirmation, cover, move, delete, and lightbox removal advance")
    func fullPhotoMutationAndLightboxRemovalWorkflow() async throws {
        let fx = try await makeFixture(prefix: "cubby-ctrl-mutations")
        defer { fx.tempDir.cleanup() }

        _ = try await fx.store.stageAndImportPhotos(
            activityId: fx.activity.id,
            payloads: [
                StagedPhotoPayload(filename: "p1.jpg", data: Data("img-1".utf8)),
                StagedPhotoPayload(filename: "p2.jpg", data: Data("img-2".utf8)),
                StagedPhotoPayload(filename: "p3.jpg", data: Data("img-3".utf8)),
                StagedPhotoPayload(filename: "p4.jpg", data: Data("img-4".utf8)),
            ]
        )

        let controller = PhotoActivityController(
            activitySummary: fx.activity,
            store: fx.store,
            faceAnalysisStore: fx.faceStore
        )
        await controller.onAppear()
        #expect(controller.detailLoadCount == 1)

        let maya = try #require(controller.roster.first(where: { $0.shortName == "Maya" }))
        let photos = controller.allPhotos
        #expect(photos.count == 4)

        // Tag all 4 photos manually — manual photoCount MUST remain 0.
        for (idx, photo) in photos.enumerated() {
            let ok = await controller.toggleManualTag(photo: photo, student: maya, currentlyTagged: false)
            #expect(ok)
            #expect(controller.detailLoadCount == 2 + idx)
        }
        let mayaAfterTag = try #require(controller.roster.first(where: { $0.studentId == maya.studentId }))
        #expect(mayaAfterTag.photoCount == 0)
        #expect(mayaAfterTag.taggedPhotoCount == 4)

        // Star photos 1..3 for report immediately; 4th triggers confirmation alert state.
        for i in 0..<3 {
            let current = try #require(controller.photosById[photos[i].id])
            let outcome = await controller.toggleReportStar(
                photo: current,
                student: maya,
                currentlyStarred: false
            )
            #expect(outcome == .selected)
        }
        let fourthPhoto = try #require(controller.photosById[photos[3].id])
        let fourthOutcome = await controller.toggleReportStar(
            photo: fourthPhoto,
            student: maya,
            currentlyStarred: false
        )
        #expect(fourthOutcome == .needsFourthPhotoConfirmation)
        let pending = try #require(controller.pendingFourthConfirm)
        #expect(pending.photoId == fourthPhoto.id)
        #expect(pending.studentId == maya.studentId)
        #expect(pending.currentCount == 3)

        // Confirm adding 4th report photo -> clears request and persists star.
        let confirmed = await controller.confirmFourthReportPhoto(
            photoId: pending.photoId,
            studentId: pending.studentId
        )
        #expect(confirmed)
        #expect(controller.pendingFourthConfirm == nil)
        #expect(controller.photosById[fourthPhoto.id]?.reportSelectedStudentIds.contains(maya.studentId) == true)

        // Unstar photo 4 cleanly.
        let fourthNowStarred = try #require(controller.photosById[fourthPhoto.id])
        let unstarOutcome = await controller.toggleReportStar(
            photo: fourthNowStarred,
            student: maya,
            currentlyStarred: true
        )
        #expect(unstarOutcome == .unselected)
        #expect(controller.photosById[fourthPhoto.id]?.reportSelectedStudentIds.isEmpty == true)

        // Set photo 1 as Activity cover.
        let p1 = try #require(controller.photosById[photos[0].id])
        let loadsBeforeCover = controller.detailLoadCount
        let covered = await controller.setAsCover(p1, fromLightbox: true)
        #expect(covered)
        #expect(controller.currentCoverPhotoId == p1.id)
        #expect(controller.detail?.activity.coverLocalPath != nil)
        #expect(controller.detailLoadCount == loadsBeforeCover + 1)

        // Open lightbox on photo 1, move it -> advances to next remaining photo cleanly.
        controller.openLightbox(mode: .browse(initialPhotoId: p1.id))
        #expect(controller.lightboxPresentation != nil)
        #expect(controller.currentLightboxPhoto?.id == p1.id)

        let loadsBeforeMove = controller.detailLoadCount
        let moveOutcome = await controller.movePhotos(
            [p1.id],
            to: fx.otherActivity.id,
            fromLightbox: true
        )
        #expect(moveOutcome == .moved(count: 1, toUnassigned: false))
        #expect(controller.detailLoadCount == loadsBeforeMove + 1)
        #expect(controller.allPhotos.count == 3)
        #expect(controller.currentLightboxPhoto?.id == photos[1].id)

        // Delete remaining photos one by one from lightbox -> auto-dismisses when last photo is removed.
        let remainingIds = controller.orderedLightboxPhotos.map(\.id)
        #expect(remainingIds.count == 3)
        for (idx, id) in remainingIds.enumerated() {
            let deleted = await controller.deletePhotos([id], fromLightbox: true)
            #expect(deleted == 1)
            if idx < remainingIds.count - 1 {
                #expect(controller.lightboxPresentation != nil)
            } else {
                #expect(controller.lightboxPresentation == nil)
                #expect(controller.lightboxSession == nil)
                #expect(controller.allPhotos.isEmpty)
            }
        }
    }

    @Test("Direct dismissFaceBox and face suggestion acceptance auto-advance review queue to completion")
    func directDismissFaceBoxAndReviewAutoAdvance() async throws {
        let fx = try await makeFixture(prefix: "cubby-ctrl-face-review")
        defer { fx.tempDir.cleanup() }

        let imported = try await fx.store.stageAndImportPhotos(
            activityId: fx.activity.id,
            payloads: [
                StagedPhotoPayload(filename: "maya_two_faces.jpg", data: Data("img-a".utf8)),
                StagedPhotoPayload(filename: "bg_face.jpg", data: Data("img-b".utf8)),
            ]
        )
        let detail = try await fx.client.photoActivityDetail(activityId: fx.activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(detail.roster.first(where: { $0.shortName == "Leo" }))

        try ctrlSeedEnrolment(
            vaultURL: fx.client.vaultURL,
            studentId: maya.studentId,
            referenceId: "ref-maya-ctrl",
            filename: "ref_maya.jpg",
            fileBytes: Data("m".utf8)
        )
        try ctrlSeedEnrolment(
            vaultURL: fx.client.vaultURL,
            studentId: leo.studentId,
            referenceId: "ref-leo-ctrl",
            filename: "ref_leo.jpg",
            fileBytes: Data("l".utf8)
        )

        let mayaEmb = ctrlUnitEmbedding(axis: 0)
        let leoEmb = ctrlUnitEmbedding(axis: 1)
        let backgroundEmb = ctrlUnitEmbedding(axis: 2)
        // Blended embedding lands in the review queue band (between FLOOR=0.60 and suggestion MARGIN).
        let ambiguousEmb = ctrlUnitEmbedding(axis: 0, secondary: (1, 0.85))

        let photo1Filename = URL(fileURLWithPath: try #require(imported[0].localFilePath)).lastPathComponent
        let photo2Filename = URL(fileURLWithPath: try #require(imported[1].localFilePath)).lastPathComponent

        fx.inference.setEnrolmentHandler(filename: "ref_maya.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 500,
                imageHeight: 500,
                faces: [ctrlDetectedFace(embedding: mayaEmb)]
            )
        }
        fx.inference.setEnrolmentHandler(filename: "ref_leo.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 500,
                imageHeight: 500,
                faces: [ctrlDetectedFace(embedding: leoEmb)]
            )
        }
        fx.inference.setPhotoHandler(filename: photo1Filename) { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [
                    ctrlDetectedFace(box: .init(x: 0.10, y: 0.15, w: 0.25, h: 0.25), embedding: mayaEmb),
                ]
            )
        }
        fx.inference.setPhotoHandler(filename: photo2Filename) { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [
                    ctrlDetectedFace(box: .init(x: 0.60, y: 0.15, w: 0.25, h: 0.25), embedding: ambiguousEmb),
                    ctrlDetectedFace(box: .init(x: 0.30, y: 0.20, w: 0.25, h: 0.25), embedding: backgroundEmb),
                ]
            )
        }

        let controller = PhotoActivityController(
            activitySummary: fx.activity,
            store: fx.store,
            faceAnalysisStore: fx.faceStore
        )
        await controller.onAppear()
        await fx.faceStore.waitForIdle(activityId: fx.activity.id)
        await controller.loadDetail()

        let eval = try #require(fx.faceStore.evaluation(for: fx.activity.id))
        #expect(eval.suggestions.count == 1)
        #expect(eval.reviewQueue.count == 1)

        // Direct FaceAnalysisStore.dismissFaceBox works without synthesizing a review item.
        let bgBox = MobileNormalizedFaceBox(x: 0.30, y: 0.20, w: 0.25, h: 0.25)
        try await fx.faceStore.dismissFaceBox(
            photoId: imported[1].id,
            faceBox: bgBox,
            activityId: fx.activity.id
        )
        #expect(
            try ctrlCountRows(
                dbURL: fx.client.vaultURL.appendingPathComponent("vault.db"),
                sql: "SELECT COUNT(*) FROM face_dismissals WHERE photo_id = '\(imported[1].id)';"
            ) == 1
        )

        // Launch reviewFaces lightbox and step through suggestion + review item via controller.
        controller.openLightbox(mode: .reviewFaces)
        #expect(controller.lightboxSession?.mode == .reviewFaces)
        #expect(controller.currentLightboxPhoto?.id == imported[0].id)

        let loadsBeforeAccept = controller.detailLoadCount
        let suggestion = try #require(eval.suggestions.first)
        let accepted = await controller.acceptSuggestion(suggestion)
        #expect(accepted)
        #expect(controller.detailLoadCount == loadsBeforeAccept + 1)
        #expect(controller.photosById[imported[0].id]?.tags.contains(where: { $0.studentId == maya.studentId }) == true)
        // Auto-advanced across photos to photo 2's remaining review item.
        #expect(controller.currentLightboxPhoto?.id == imported[1].id)
        #expect(controller.lightboxSession?.isReviewComplete == false)

        // Dismiss the remaining review box directly through PhotoActivityController.dismissFaceBox.
        let reviewItem = try #require(controller.reviewQueue.first)
        let dismissed = await controller.dismissFaceBox(
            photoId: reviewItem.photoId,
            faceBox: reviewItem.faceBox
        )
        #expect(dismissed)
        #expect(controller.lightboxSession?.isReviewComplete == true)
        #expect(controller.totalPendingFacesCount == 0)
    }

    @Test("CubbyAppEnvironment wires faceAnalysisStore.reconcileAfterSync() on syncStore.onVaultDidSync")
    func environmentWiresReconcileAfterSyncOnVaultDidSync() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-ctrl-reconcile-sync")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let inference = ControllerScriptedFaceInference()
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
            powerThermalMonitor: ControllerStubPowerThermalMonitor(),
            todayOverride: "2026-10-15"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        let client = try #require(env.client)
        let photosStore = try #require(env.classPhotosStore)
        let faceStore = try #require(env.faceAnalysisStore)
        let syncStore = try #require(env.syncStore)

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
        let imported = try await photosStore.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [StagedPhotoPayload(filename: "maya_circle.jpg", data: Data("img".utf8))]
        )
        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))

        try ctrlSeedEnrolment(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceId: "ref-maya-env-sync",
            filename: "ref_maya_env.jpg",
            fileBytes: Data("m".utf8)
        )

        let mayaEmb = ctrlUnitEmbedding(axis: 0)
        let photoFilename = URL(fileURLWithPath: try #require(imported[0].localFilePath)).lastPathComponent
        inference.setEnrolmentHandler(filename: "ref_maya_env.jpg") { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 500,
                imageHeight: 500,
                faces: [ctrlDetectedFace(embedding: mayaEmb)]
            )
        }
        inference.setPhotoHandler(filename: photoFilename) { _ in
            FaceInferenceOutput(
                modelId: FaceModelConstants.modelId,
                imageWidth: 1000,
                imageHeight: 1000,
                faces: [ctrlDetectedFace(embedding: mayaEmb)]
            )
        }

        await faceStore.onActivityOpened(activityId: activity.id)
        await faceStore.waitForIdle(activityId: activity.id)
        #expect(faceStore.evaluation(for: activity.id)?.suggestions.count == 1)
        #expect(faceStore.lastReconcileResult == nil)

        // Simulate remote Forget face data + consent revocation arriving from MacBook sync.
        try ctrlExecuteSQL(
            [
                "DELETE FROM face_references WHERE student_id = '\(maya.studentId)';",
                "UPDATE students SET face_consent = 0 WHERE id = '\(maya.studentId)';",
            ],
            dbURL: client.vaultURL.appendingPathComponent("vault.db")
        )
        try await client.reloadVault()

        // Firing syncStore.onVaultDidSync MUST invoke faceAnalysisStore.reconcileAfterSync().
        syncStore.onVaultDidSync?()
        await env.refreshAllOpenStores()

        let reconcile = try #require(faceStore.lastReconcileResult)
        #expect(reconcile.purgedStudentIds.contains(maya.studentId))
        #expect(reconcile.deletedEnrolmentEmbeddingCount >= 1)
        #expect(faceStore.evaluation(for: activity.id)?.suggestions.isEmpty == true)
        #expect(
            try ctrlCountRows(
                dbURL: storage.faceCacheDatabaseURL,
                sql: "SELECT COUNT(*) FROM cached_enrolment_embeddings WHERE student_id = '\(maya.studentId)';"
            ) == 0
        )
    }

    @Test("Parent album selection and batch selection prune removed photos automatically")
    func parentAlbumAndBatchSelectionPruneAfterDelete() async throws {
        let fx = try await makeFixture(prefix: "cubby-ctrl-prune")
        defer { fx.tempDir.cleanup() }

        _ = try await fx.store.stageAndImportPhotos(
            activityId: fx.activity.id,
            payloads: [
                StagedPhotoPayload(filename: "a.jpg", data: Data("img-a".utf8)),
                StagedPhotoPayload(filename: "b.jpg", data: Data("img-b".utf8)),
            ]
        )

        let controller = PhotoActivityController(
            activitySummary: fx.activity,
            store: fx.store,
            faceAnalysisStore: fx.faceStore
        )
        await controller.onAppear()

        let photos = controller.allPhotos
        #expect(controller.enterPickForParentsMode() == true)
        controller.toggleParentPhoto(photos[0])
        controller.toggleParentPhoto(photos[1])
        #expect(controller.parentSelection.selectedPhotoIds.count == 2)

        // Delete one photo -> parent selection prunes deleted ID cleanly.
        _ = await controller.deletePhotos([photos[0].id])
        #expect(controller.parentSelection.selectedPhotoIds == [photos[1].id])

        // Switch to batch manage, select remaining photo, delete -> exits batch mode cleanly.
        controller.exitSelectionMode()
        controller.enterManageBatchMode()
        controller.toggleBatchSelection(photoId: photos[1].id)
        #expect(controller.batchSelectedPhotoIds == [photos[1].id])
        _ = await controller.deletePhotos([photos[1].id])
        #expect(controller.selectionMode == .none)
        #expect(controller.batchSelectedPhotoIds.isEmpty)
    }
}
