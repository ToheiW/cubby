import CubbyAppCore
import CubbyClient
import CubbySync
import Foundation
import SQLite3
import SwiftUI
import Testing

@MainActor
@Suite("Settings → Classroom Storage Store, Safe Offload & Clear Face Cache")
struct ClassroomStorageTests {
    @Test("Loads full Classroom Storage breakdown, enforces unpaired/unsynced offload refusal, and performs safe manual offload")
    func storageBreakdownOffloadSafetyGuardAndManualOffload() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-classroom-storage")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        let classroom = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Cedars",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let fall = try await client.createSemester(
            CreateMobileSemesterInput(
                name: "2026–27 Fall",
                startDate: "2026-09-01",
                endDate: "2027-01-20"
            )
        )
        let spring = try await client.createSemester(
            CreateMobileSemesterInput(
                name: "2026–27 Spring",
                startDate: "2027-02-01",
                endDate: "2027-06-30"
            )
        )

        let fallActivity = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: classroom.id,
                semesterId: fall.id,
                name: "Leaf Walk",
                activityDate: "2026-10-12",
                description: nil,
                category: .ib
            )
        )
        let springActivity = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: classroom.id,
                semesterId: spring.id,
                name: "Garden Planting",
                activityDate: "2027-03-04",
                description: nil,
                category: .art
            )
        )

        let fallPhotos = try await client.importClassroomPhotos(
            activityId: fallActivity.id,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "fall_01.jpg",
                    bytes: Data(repeating: 0xAA, count: 4096),
                    capturedAt: nil
                ),
                ImportMobileClassroomPhotoBytesInput(
                    filename: "fall_02.jpg",
                    bytes: Data(repeating: 0xBB, count: 2048),
                    capturedAt: nil
                ),
            ]
        )
        _ = try await client.setPhotoActivityCover(
            activityId: fallActivity.id,
            filename: "fall_cover.jpg",
            bytes: Data(repeating: 0xCC, count: 512)
        )

        let springPhotos = try await client.importClassroomPhotos(
            activityId: springActivity.id,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "spring_01.jpg",
                    bytes: Data(repeating: 0xDD, count: 3072),
                    capturedAt: nil
                ),
            ]
        )
        let unassignedPhotos = try await client.importClassroomPhotos(
            activityId: nil,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "unassigned_01.jpg",
                    bytes: Data(repeating: 0xEE, count: 1024),
                    capturedAt: nil
                ),
            ]
        )

        // Archive Fall semester as if synced from MacBook.
        try executeStorageVaultSQL(
            [
                "UPDATE semesters SET archived = 1 WHERE id = '\(fall.id)';",
            ],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()

        let store = ClassroomStorageStore(client: client)
        await store.load()

        let summary = try #require(store.summary)
        #expect(summary.semesters.count == 2)
        #expect(summary.unassignedPhotoCount == 1)
        #expect(summary.unassignedBytes == 1024)
        #expect(summary.coversBytes == 512)
        #expect(summary.totalVaultBytes >= 4096 + 2048 + 3072 + 1024 + 512)
        #expect(store.archivedSemesters.map(\.semesterId) == [fall.id])
        #expect(store.activeSemesters.map(\.semesterId) == [spring.id])
        #expect(store.reclaimableArchivedBytes == 6144)
        #expect(store.reclaimableArchivedPhotoCount == 2)

        // 1. Unpaired device must refuse offload with a clear explanation.
        #expect(!store.canOffloadAllArchivedSemesters)
        let unpairedReason = try #require(store.offloadDisabledReason)
        #expect(unpairedReason.localizedCaseInsensitiveContains("Pair"))
        let fallSummary = try #require(store.archivedSemesters.first)
        #expect(!store.canOffloadSemester(fallSummary))

        // 2. Paired device with unpushed local ops must ALSO refuse offload.
        try executeStorageVaultSQL(
            [
                """
                INSERT INTO sync_peers (
                    peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at
                ) VALUES (
                    'mac-1', 'MacBook Pro', 0, 0, '2026-10-15T09:00:00Z', '2026-10-15T09:00:00Z'
                );
                """,
            ],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()
        await store.refresh()

        #expect(!store.canOffloadAllArchivedSemesters)
        let unsyncedReason = try #require(store.offloadDisabledReason)
        #expect(unsyncedReason.localizedCaseInsensitiveContains("Sync"))

        // 3. After all local outbox ops are marked pushed (synced peer state), offload succeeds.
        try executeStorageVaultSQL(
            [
                "UPDATE sync_peers SET last_pushed_seq = COALESCE((SELECT MAX(seq) FROM sync_outbox), 0) WHERE peer_device_id = 'mac-1';",
            ],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()
        await store.refresh()

        #expect(store.canOffloadAllArchivedSemesters)
        #expect(store.canOffloadSemester(fallSummary))
        #expect(store.offloadDisabledReason == nil)

        var mutationNotifications = 0
        store.onVaultDidMutate = { mutationNotifications += 1 }

        await store.offloadSemester(id: fall.id)
        #expect(store.errorMessage == nil)
        #expect(mutationNotifications == 1)
        let offloadResult = try #require(store.lastOffloadResult)
        #expect(offloadResult.offloadedPhotoCount == 2)
        #expect(offloadResult.bytesReclaimed == 6144)

        // Re-check storage metrics: Fall now has 0 on-disk photos & 2 offloaded, while Spring, Unassigned, and Covers remain intact.
        let postSummary = try #require(store.summary)
        let postFall = try #require(postSummary.semesters.first(where: { $0.semesterId == fall.id }))
        let postSpring = try #require(postSummary.semesters.first(where: { $0.semesterId == spring.id }))
        #expect(postFall.onDiskPhotoCount == 0)
        #expect(postFall.offloadedPhotoCount == 2)
        #expect(postFall.onDiskBytes == 0)
        #expect(postSpring.onDiskPhotoCount == 1)
        #expect(postSpring.onDiskBytes == 3072)
        #expect(postSummary.unassignedPhotoCount == 1)
        #expect(postSummary.unassignedBytes == 1024)
        #expect(postSummary.coversBytes == 512)
        #expect(!store.canOffloadAllArchivedSemesters)

        for p in fallPhotos {
            let path = try #require(p.localFilePath)
            #expect(!FileManager.default.fileExists(atPath: path))
        }
        let springPath = try #require(springPhotos[0].localFilePath)
        #expect(FileManager.default.fileExists(atPath: springPath))
        let unassignedPath = try #require(unassignedPhotos[0].localFilePath)
        #expect(FileManager.default.fileExists(atPath: unassignedPath))
    }

    @Test("Offload Archived Semesters reclaims all archived semesters together and Clear Local Face Cache preserves Vault consent & refs")
    func offloadAllArchivedSemestersAndClearFaceCache() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-storage-clear-cache")
        defer { tempDir.cleanup() }

        let defaultsSuite = "cubby.test.storage.\(UUID().uuidString)"
        let userDefaults = try #require(UserDefaults(suiteName: defaultsSuite))
        defer { userDefaults.removePersistentDomain(forName: defaultsSuite) }

        let env = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: tempDir.url),
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: StubOperateSyncGateway(),
            syncPreferences: SyncPreferencesStore(suiteName: defaultsSuite),
            geminiTransport: StubOperateGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            userDefaults: userDefaults,
            todayOverride: "2026-10-15"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        let client = try #require(env.client)
        let syncStore = try #require(env.syncStore)
        let storageStore = try #require(env.classroomStorageStore)

        // Auto-offload defaults to true and persists cleanly through SyncStore.
        #expect(syncStore.autoOffloadArchivedSemesters == true)

        let classroom = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Oaks",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let archivedSem = try await client.createSemester(
            CreateMobileSemesterInput(
                name: "2025–26 Spring",
                startDate: "2026-02-01",
                endDate: "2026-06-30"
            )
        )
        let activity = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: classroom.id,
                semesterId: archivedSem.id,
                name: "Sports Day",
                activityDate: "2026-05-10",
                description: nil,
                category: .ib
            )
        )
        let imported = try await client.importClassroomPhotos(
            activityId: activity.id,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "sports_01.jpg",
                    bytes: Data(repeating: 0x33, count: 4096),
                    capturedAt: nil
                ),
            ]
        )
        let photo = try #require(imported.first)
        let detail = try await client.photoActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first)

        // Seed Vault face_consent & enrolment ref first, then populate FaceCache with embeddings.
        var unitVec = [Float](repeating: 0.0, count: 128)
        unitVec[0] = 1.0
        try executeStorageVaultSQL(
            [
                "UPDATE students SET face_consent = 1 WHERE id = '\(maya.studentId)';",
                """
                INSERT INTO face_references (
                    id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
                    enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
                ) VALUES (
                    'ref-maya-1', '\(maya.studentId)', NULL, 'classroom_photos/enrolments/ref-maya-1/ref.jpg',
                    'deadbeef', 1024, 0.1, 0.1, 0.3, 0.3, '2026-05-10T10:00:00Z'
                );
                """,
            ],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()

        _ = try await client.storeFaceEnrolmentEmbedding(
            faceReferenceId: "ref-maya-1",
            modelId: "yunet2023mar-sface2021dec-coreml-v1",
            embedding: unitVec
        )
        try await client.recordPhotoFaceAnalysis(
            photoId: photo.id,
            modelId: "yunet2023mar-sface2021dec-coreml-v1",
            faces: [
                MobileDetectedFaceInput(
                    faceBox: MobileNormalizedFaceBox(x: 0.2, y: 0.2, w: 0.3, h: 0.3),
                    pixelWidth: 160,
                    score: 0.92,
                    sharpness: 65,
                    frontal: true,
                    embedding: unitVec
                ),
            ]
        )
        try executeStorageVaultSQL(
            [
                "UPDATE semesters SET archived = 1 WHERE id = '\(archivedSem.id)';",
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

        await storageStore.load()
        #expect(storageStore.canOffloadAllArchivedSemesters)
        #expect((storageStore.summary?.faceCacheBytes ?? 0) > 0)

        // Instantiate ClassroomStorageView to verify view construction compiles and wires cleanly.
        _ = ClassroomStorageView(store: storageStore, syncStore: syncStore)

        // Clear Local Face Cache must reclaim cache rows without touching Vault consent/references/photos.
        await storageStore.clearLocalFaceCache()
        #expect(storageStore.errorMessage == nil)
        let clearResult = try #require(storageStore.lastClearFaceCacheResult)
        #expect(clearResult.deletedEnrolmentEmbeddingCount >= 1)
        #expect(clearResult.deletedPhotoFaceCount >= 1)
        #expect(clearResult.deletedPhotoStateCount >= 1)

        let timelineAfterClear = try await client.studentTimeline(studentId: maya.studentId)
        #expect(timelineAfterClear.photoSummary.faceConsent)
        #expect(timelineAfterClear.photoSummary.faceReferenceCount == 1)

        // Offload all archived semesters.
        await storageStore.offloadArchivedSemesters()
        #expect(storageStore.errorMessage == nil)
        let batchResult = try #require(storageStore.lastOffloadResult)
        #expect(batchResult.offloadedPhotoCount == 1)
        #expect(batchResult.bytesReclaimed == 4096)
    }

    @Test
    func clearLocalFaceCacheRunsBeforeHookAndDropsStaleClientGeneration() async throws {
        let dir1 = try OperateTestTempDir(prefix: "cubby-storage-hook-1")
        let dir2 = try OperateTestTempDir(prefix: "cubby-storage-hook-2")
        defer {
            dir1.cleanup()
            dir2.cleanup()
        }

        let client1 = try await CubbyClient.openPrivateVault(
            storage: PrivateVaultStorage(baseDirectoryURL: dir1.url)
        )
        let client2 = try await CubbyClient.openPrivateVault(
            storage: PrivateVaultStorage(baseDirectoryURL: dir2.url)
        )

        let classroom = try await client1.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-27",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let sem = try await client1.createSemester(
            CreateMobileSemesterInput(name: "2026-27 Fall", startDate: "2026-09-01", endDate: "2027-01-31")
        )
        let activity = try await client1.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: classroom.id,
                semesterId: sem.id,
                name: "Music",
                activityDate: "2026-10-10",
                description: nil,
                category: .art
            )
        )
        let imported = try await client1.importClassroomPhotos(
            activityId: activity.id,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "music.jpg",
                    bytes: Data(repeating: 0x44, count: 2048),
                    capturedAt: nil
                ),
            ]
        )
        let photo = try #require(imported.first)
        try await client1.recordPhotoFaceAnalysis(
            photoId: photo.id,
            modelId: "yunet2023mar-sface2021dec-coreml-v1",
            faces: []
        )

        // 1. Verify onBeforeClearFaceCache runs BEFORE client.clearLocalFaceCache() and onFaceCacheDidClear runs AFTER.
        var eventOrder: [String] = []
        let store = ClassroomStorageStore(
            client: client1,
            onBeforeClearFaceCache: {
                let evalBefore = try? await client1.activityFaceEvaluation(
                    activityId: activity.id,
                    activeModelId: "yunet2023mar-sface2021dec-coreml-v1"
                )
                if (evalBefore?.jobProgress.analysedPhotos ?? 0) == 1 {
                    eventOrder.append("before:still-cached")
                } else {
                    eventOrder.append("before:already-cleared")
                }
            },
            onFaceCacheDidClear: {
                eventOrder.append("after")
            }
        )

        await store.clearLocalFaceCache()
        #expect(eventOrder == ["before:still-cached", "after"])
        #expect(store.lastClearFaceCacheResult?.deletedPhotoStateCount == 1)

        // 2. Re-populate cache, then swap client inside onBeforeClearFaceCache -> stale generation must abort cleanly!
        try await client1.recordPhotoFaceAnalysis(
            photoId: photo.id,
            modelId: "yunet2023mar-sface2021dec-coreml-v1",
            faces: []
        )
        var staleAfterCalled = false
        let raceStore = ClassroomStorageStore(client: client1)
        raceStore.onBeforeClearFaceCache = { () async -> Void in
            raceStore.attachClient(client2)
        }
        raceStore.onFaceCacheDidClear = {
            staleAfterCalled = true
        }

        await raceStore.clearLocalFaceCache()
        #expect(!staleAfterCalled)
        #expect(raceStore.lastClearFaceCacheResult == nil)
        #expect(raceStore.statusMessage == nil)
        #expect(!raceStore.isClearingFaceCache)
        let evalStillIntact = try await client1.activityFaceEvaluation(
            activityId: activity.id,
            activeModelId: "yunet2023mar-sface2021dec-coreml-v1"
        )
        #expect(evalStillIntact.jobProgress.analysedPhotos == 1)
    }
}

private nonisolated func executeStorageVaultSQL(_ statements: [String], vaultURL: URL) throws {
    let dbPath = vaultURL.appendingPathComponent("vault.db").path
    var db: OpaquePointer?
    guard sqlite3_open(dbPath, &db) == SQLITE_OK, let db else {
        throw NSError(
            domain: "ClassroomStorageTests",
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
                domain: "ClassroomStorageTests",
                code: Int(rc),
                userInfo: [NSLocalizedDescriptionKey: message]
            )
        }
    }
}
