import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("ShareStagingStore URL Copy, Idempotent Ingestion & Corrupt Recovery")
struct ShareStagingStoreTests {
    @Test func `stages multi-megabyte file via disk copy and ingests idempotently into real Inbox`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-staging")
        defer { tempDir.cleanup() }

        let vaultDir = tempDir.url.appendingPathComponent("PrivateVault", isDirectory: true)
        let stagingRoot = tempDir.url.appendingPathComponent("AppGroupRoot", isDirectory: true)
        let sourceDir = tempDir.url.appendingPathComponent("Sources", isDirectory: true)
        try FileManager.default.createDirectory(at: sourceDir, withIntermediateDirectories: true)

        // Create a 3 MB PDF fixture and a small MP3 fixture.
        let pdfSource = sourceDir.appendingPathComponent("Unit 4 Flashcards.pdf")
        var pdfBytes = Data("%PDF-1.4\n".utf8)
        pdfBytes.append(Data(repeating: 0x41, count: 3 * 1024 * 1024))
        try pdfBytes.write(to: pdfSource)

        let audioSource = sourceDir.appendingPathComponent("greeting-song.mp3")
        let audioBytes = Data([0x49, 0x44, 0x33, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10])
        try audioBytes.write(to: audioSource)

        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )
        let pdfManifest = try store.stageFile(
            from: pdfSource,
            suggestedFilename: "Unit 4 Flashcards.pdf",
            utTypeIdentifier: "com.adobe.pdf",
            postNotification: false
        )
        let audioManifest = try store.stageFile(
            from: audioSource,
            suggestedFilename: "greeting-song.mp3",
            utTypeIdentifier: "public.mp3",
            postNotification: false
        )

        #expect(pdfManifest.schemaVersion == ShareStagingConstants.currentSchemaVersion)
        #expect(pdfManifest.byteSize == Int64(pdfBytes.count))
        #expect(audioManifest.byteSize == Int64(audioBytes.count))

        let client = try await CubbyClient.openOrCreate(at: vaultDir)

        // First ingestion moves both staged files into the private Vault Inbox and cleans staging.
        let firstReport = await store.ingestPendingItems(into: client)
        #expect(firstReport.ingestedItems.count == 2)
        #expect(firstReport.quarantinedEntryNames.isEmpty)
        #expect(firstReport.failedItemIds.isEmpty)

        let inbox = try await client.inbox()
        #expect(inbox.items.count == 2)
        let inboxNames = Set(inbox.items.map(\.filename))
        #expect(inboxNames.contains("Unit 4 Flashcards.pdf"))
        #expect(inboxNames.contains("greeting-song.mp3"))

        let remainingAfterFirst = try FileManager.default.contentsOfDirectory(
            atPath: store.stagingDirectoryURL.path
        )
        #expect(remainingAfterFirst.isEmpty)

        // Second ingestion is strictly idempotent.
        let secondReport = await store.ingestPendingItems(into: client)
        #expect(secondReport.ingestedItems.isEmpty)
        #expect(secondReport.quarantinedEntryNames.isEmpty)
        #expect(secondReport.failedItemIds.isEmpty)

        // Removing an already-removed staged item ID is idempotent.
        try store.removeStagedItem(id: pdfManifest.id)
        try store.removeStagedItem(id: pdfManifest.id)
    }

    @Test func `rejects directories and symlinks when staging`() throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-reject")
        defer { tempDir.cleanup() }

        let store = ShareStagingStore(rootURL: tempDir.url.appendingPathComponent("Group"))
        let subdir = tempDir.url.appendingPathComponent("Folder", isDirectory: true)
        try FileManager.default.createDirectory(at: subdir, withIntermediateDirectories: true)

        #expect(throws: ShareStagingError.self) {
            _ = try store.stageFile(from: subdir, postNotification: false)
        }

        let targetFile = tempDir.url.appendingPathComponent("real.txt")
        try Data("hi".utf8).write(to: targetFile)
        let symlink = tempDir.url.appendingPathComponent("link.txt")
        try FileManager.default.createSymbolicLink(at: symlink, withDestinationURL: targetFile)

        #expect(throws: ShareStagingError.self) {
            _ = try store.stageFile(from: symlink, postNotification: false)
        }
    }

    @Test func `quarantines corrupt and partial manifests without blocking valid staged files`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-corrupt")
        defer { tempDir.cleanup() }

        let fm = FileManager.default
        let vaultDir = tempDir.url.appendingPathComponent("PrivateVault", isDirectory: true)
        let stagingRoot = tempDir.url.appendingPathComponent("AppGroupRoot", isDirectory: true)
        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )

        // 1. One valid PDF staged normally.
        let validSource = tempDir.url.appendingPathComponent("valid-worksheet.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: validSource)
        _ = try store.stageFile(
            from: validSource,
            suggestedFilename: "valid-worksheet.pdf",
            utTypeIdentifier: "com.adobe.pdf",
            postNotification: false
        )

        // 2. Stale `.tmp-*` directory left behind by a crashed Share Extension (> 5 min old).
        let partialDir = store.stagingDirectoryURL.appendingPathComponent(".tmp-aborted", isDirectory: true)
        try fm.createDirectory(at: partialDir, withIntermediateDirectories: true)
        try fm.setAttributes(
            [.modificationDate: Date().addingTimeInterval(-600)],
            ofItemAtPath: partialDir.path
        )

        // 3. Entry with malformed JSON manifest.
        let badJsonDir = store.stagingDirectoryURL.appendingPathComponent("bad-json", isDirectory: true)
        try fm.createDirectory(at: badJsonDir, withIntermediateDirectories: true)
        try Data("{not valid json".utf8).write(
            to: badJsonDir.appendingPathComponent(ShareStagingConstants.manifestFilename)
        )

        // 4. Entry missing manifest.json altogether.
        let noManifestDir = store.stagingDirectoryURL.appendingPathComponent("no-manifest", isDirectory: true)
        try fm.createDirectory(at: noManifestDir, withIntermediateDirectories: true)
        try Data("orphan".utf8).write(to: noManifestDir.appendingPathComponent("payload.pdf"))

        // 5. Entry with valid manifest JSON pointing to a missing payload.
        let missingPayloadDir = store.stagingDirectoryURL.appendingPathComponent("missing-payload", isDirectory: true)
        try fm.createDirectory(at: missingPayloadDir, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let missingManifest = ShareStagingManifest(
            id: UUID(),
            payloadFilename: "payload.pdf",
            suggestedFilename: "missing.pdf",
            utTypeIdentifier: "com.adobe.pdf",
            byteSize: 12,
            createdAt: Date()
        )
        try encoder.encode(missingManifest).write(
            to: missingPayloadDir.appendingPathComponent(ShareStagingConstants.manifestFilename)
        )

        // 6. Entry attempting path traversal in payloadFilename.
        let traversalDir = store.stagingDirectoryURL.appendingPathComponent("path-traversal", isDirectory: true)
        try fm.createDirectory(at: traversalDir, withIntermediateDirectories: true)
        let traversalManifest = ShareStagingManifest(
            id: UUID(),
            payloadFilename: "../escape.pdf",
            suggestedFilename: "escape.pdf",
            utTypeIdentifier: "com.adobe.pdf",
            byteSize: 12,
            createdAt: Date()
        )
        try encoder.encode(traversalManifest).write(
            to: traversalDir.appendingPathComponent(ShareStagingConstants.manifestFilename)
        )

        // 7. Entry whose payload is a symlink instead of a regular file.
        let symlinkDir = store.stagingDirectoryURL.appendingPathComponent("symlink-payload", isDirectory: true)
        try fm.createDirectory(at: symlinkDir, withIntermediateDirectories: true)
        let symlinkManifest = ShareStagingManifest(
            id: UUID(),
            payloadFilename: "payload.pdf",
            suggestedFilename: "symlink.pdf",
            utTypeIdentifier: "com.adobe.pdf",
            byteSize: 12,
            createdAt: Date()
        )
        try encoder.encode(symlinkManifest).write(
            to: symlinkDir.appendingPathComponent(ShareStagingConstants.manifestFilename)
        )
        try fm.createSymbolicLink(
            at: symlinkDir.appendingPathComponent("payload.pdf"),
            withDestinationURL: validSource
        )

        // 8. Stray top-level file inside ShareStaging/.
        try Data("stray".utf8).write(to: store.stagingDirectoryURL.appendingPathComponent("stray.txt"))

        let client = try await CubbyClient.openOrCreate(at: vaultDir)
        let report = await store.ingestPendingItems(into: client)

        #expect(report.ingestedItems.count == 1)
        #expect(report.ingestedItems.first?.filename == "valid-worksheet.pdf")
        #expect(report.quarantinedEntryNames.count == 7)
        #expect(report.failedItemIds.isEmpty)

        // Staging directory is now clean and all 7 broken entries were moved to quarantine.
        let remainingStaging = try fm.contentsOfDirectory(atPath: store.stagingDirectoryURL.path)
        #expect(remainingStaging.isEmpty)
        let quarantined = try fm.contentsOfDirectory(atPath: store.quarantineDirectoryURL.path)
        #expect(quarantined.count == 7)
    }

    @MainActor
    @Test func `CubbyAppEnvironment ingests staged items on launch and foreground return`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-app-env")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let stagingStore = ShareStagingStore(
            rootURL: tempDir.url.appendingPathComponent("AppGroup", isDirectory: true),
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: InMemoryKeychainStore(),
            shareStagingStore: stagingStore
        )
        defer { environment.stopObservingShareStaging() }

        // Stage a file before initial launch.
        let fileA = tempDir.url.appendingPathComponent("launch-note.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: fileA)
        _ = try stagingStore.stageFile(from: fileA, postNotification: false)

        await environment.bootstrapIfNeeded()
        #expect(environment.client != nil)
        #expect(environment.lastShareIngestionReport?.ingestedItems.count == 1)

        // Stage another file while "backgrounded", then return to foreground.
        let fileB = tempDir.url.appendingPathComponent("foreground-image.png")
        try Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]).write(to: fileB)
        _ = try stagingStore.stageFile(from: fileB, postNotification: false)

        await environment.handleForegroundReturn()
        #expect(environment.lastShareIngestionReport?.ingestedItems.count == 1)

        let client = try #require(environment.client)
        let inbox = try await client.inbox()
        #expect(inbox.items.count == 2)
    }

    @Test func `skips fresh active .tmp-* directories while quarantining stale abandoned ones`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-tmp-age")
        defer { tempDir.cleanup() }

        let fm = FileManager.default
        let vaultDir = tempDir.url.appendingPathComponent("PrivateVault", isDirectory: true)
        let stagingRoot = tempDir.url.appendingPathComponent("AppGroupRoot", isDirectory: true)
        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )

        let validSource = tempDir.url.appendingPathComponent("ready.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: validSource)
        _ = try store.stageFile(from: validSource, postNotification: false)

        // Fresh in-progress `.tmp-active` must NOT be touched.
        let freshTmp = store.stagingDirectoryURL.appendingPathComponent(".tmp-active", isDirectory: true)
        try fm.createDirectory(at: freshTmp, withIntermediateDirectories: true)

        // Stale `.tmp-stale` (10 minutes old) must be quarantined.
        let staleTmp = store.stagingDirectoryURL.appendingPathComponent(".tmp-stale", isDirectory: true)
        try fm.createDirectory(at: staleTmp, withIntermediateDirectories: true)
        try fm.setAttributes(
            [.modificationDate: Date().addingTimeInterval(-600)],
            ofItemAtPath: staleTmp.path
        )

        let client = try await CubbyClient.openOrCreate(at: vaultDir)
        let report = await store.ingestPendingItems(into: client)

        #expect(report.ingestedItems.count == 1)
        #expect(report.quarantinedEntryNames == [".tmp-stale"])
        #expect(fm.fileExists(atPath: freshTmp.path))
        #expect(!fm.fileExists(atPath: staleTmp.path))
    }

    @Test func `quarantines truncated payload whose on-disk size disagrees with manifest byteSize`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-truncated")
        defer { tempDir.cleanup() }

        let vaultDir = tempDir.url.appendingPathComponent("PrivateVault", isDirectory: true)
        let stagingRoot = tempDir.url.appendingPathComponent("AppGroupRoot", isDirectory: true)
        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )

        let source = tempDir.url.appendingPathComponent("worksheet.pdf")
        try Data("%PDF-1.4\n0123456789abcdef\n%%EOF\n".utf8).write(to: source)
        let manifest = try store.stageFile(from: source, postNotification: false)

        // Corrupt the staged payload by truncating it on disk.
        let payloadURL = store.stagingDirectoryURL
            .appendingPathComponent(manifest.id.uuidString, isDirectory: true)
            .appendingPathComponent(manifest.payloadFilename, isDirectory: false)
        try Data("%PDF".utf8).write(to: payloadURL)

        let client = try await CubbyClient.openOrCreate(at: vaultDir)
        let report = await store.ingestPendingItems(into: client)

        #expect(report.ingestedItems.isEmpty)
        #expect(report.quarantinedEntryNames == [manifest.id.uuidString])
        #expect(report.failedItemIds.isEmpty)
    }

    @Test func `quarantines permanently validation-rejected entries instead of looping forever`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-validation")
        defer { tempDir.cleanup() }

        let fm = FileManager.default
        let vaultDir = tempDir.url.appendingPathComponent("PrivateVault", isDirectory: true)
        let stagingRoot = tempDir.url.appendingPathComponent("AppGroupRoot", isDirectory: true)
        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )

        // Office lock file name (`~$draft.docx`) is permanently rejected by Inbox validation.
        let source = tempDir.url.appendingPathComponent("~$draft.docx")
        try Data([0x50, 0x4B, 0x03, 0x04]).write(to: source)
        let manifest = try store.stageFile(
            from: source,
            suggestedFilename: "~$draft.docx",
            postNotification: false
        )

        let client = try await CubbyClient.openOrCreate(at: vaultDir)
        let firstReport = await store.ingestPendingItems(into: client)

        #expect(firstReport.ingestedItems.isEmpty)
        #expect(firstReport.failedItemIds.isEmpty)
        #expect(firstReport.quarantinedEntryNames == [manifest.id.uuidString])

        let remaining = try fm.contentsOfDirectory(atPath: store.stagingDirectoryURL.path)
        #expect(remaining.isEmpty)

        // Subsequent foreground pass is a clean no-op.
        let secondReport = await store.ingestPendingItems(into: client)
        #expect(secondReport.ingestedItems.isEmpty)
        #expect(secondReport.quarantinedEntryNames.isEmpty)
        #expect(secondReport.failedItemIds.isEmpty)
    }

    @MainActor
    @Test func `concurrent launch, foreground return, and Darwin notification ingest exactly once with zero duplicates`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-race")
        defer { tempDir.cleanup() }

        let notifName = "com.cubby.lessonvault.racetest.\(UUID().uuidString)"
        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let stagingStore = ShareStagingStore(
            rootURL: tempDir.url.appendingPathComponent("AppGroup", isDirectory: true),
            darwinNotificationName: notifName
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: InMemoryKeychainStore(),
            shareStagingStore: stagingStore
        )
        defer { environment.stopObservingShareStaging() }

        let source = tempDir.url.appendingPathComponent("Handout.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: source)
        _ = try stagingStore.stageFile(
            from: source,
            suggestedFilename: "Handout.pdf",
            postNotification: false
        )

        // Fire concurrent boot + foreground + Darwin wakes simultaneously.
        async let bootA: Void = environment.bootstrapIfNeeded()
        async let bootB: Void = environment.handleForegroundReturn()
        async let bootC: Void = environment.bootstrapIfNeeded()
        _ = await (bootA, bootB, bootC)

        ShareStagingDarwinNotifier.postStagingUpdated(notificationName: notifName)
        async let ingestA = environment.ingestPendingSharedFiles()
        async let ingestB: Void = environment.handleForegroundReturn()
        _ = await (ingestA, ingestB)

        let client = try #require(environment.client)
        let inbox = try await client.inbox()
        #expect(inbox.items.count == 1)
        #expect(inbox.items.first?.filename == "Handout.pdf")
        #expect(environment.lastShareIngestionReport?.failedItemIds.isEmpty == true)
    }

    @Test func `decodes v1 manifest as inbox and v2 manifests with classroomPhoto destinations`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-share-v1-v2")
        defer { tempDir.cleanup() }

        let fm = FileManager.default
        let vaultDir = tempDir.url.appendingPathComponent("PrivateVault", isDirectory: true)
        let stagingRoot = tempDir.url.appendingPathComponent("AppGroupRoot", isDirectory: true)
        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.test.\(UUID().uuidString)"
        )

        // Write a v1 manifest on disk (no `destination` field, `schemaVersion: 1`).
        let v1Id = UUID()
        let v1Dir = store.stagingDirectoryURL.appendingPathComponent(v1Id.uuidString, isDirectory: true)
        try fm.createDirectory(at: v1Dir, withIntermediateDirectories: true)
        let v1Payload = Data("%PDF-1.4\n%%EOF\n".utf8)
        try v1Payload.write(to: v1Dir.appendingPathComponent("payload.pdf"))
        let v1ManifestJSON = """
        {
          "byteSize": \(v1Payload.count),
          "createdAt": "2026-10-15T10:00:00Z",
          "id": "\(v1Id.uuidString)",
          "payloadFilename": "payload.pdf",
          "schemaVersion": 1,
          "suggestedFilename": "Legacy-Worksheet.pdf",
          "utTypeIdentifier": "com.adobe.pdf"
        }
        """
        try Data(v1ManifestJSON.utf8).write(
            to: v1Dir.appendingPathComponent(ShareStagingConstants.manifestFilename)
        )

        // Write recent-activities snapshot alongside ShareStaging/ without triggering quarantine.
        let snapshot = ShareRecentActivitiesSnapshot(
            updatedAt: Date(),
            lastUsedActivityId: "act-1",
            lastUsedDate: "2026-10-15",
            activities: [
                ShareRecentActivity(
                    id: "act-1",
                    name: "Leaf Rubbings",
                    activityDate: "2026-10-15",
                    categoryLabel: "Art"
                )
            ]
        )
        try store.writeRecentActivitiesSnapshot(snapshot)
        let loadedSnapshot = store.readRecentActivitiesSnapshot()
        #expect(loadedSnapshot?.activities.count == 1)
        #expect(loadedSnapshot?.lastUsedActivityId == "act-1")

        let client = try await CubbyClient.openOrCreate(at: vaultDir)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let semester = try await client.createSemester(
            CreateMobileSemesterInput(name: "2026–27 Fall", startDate: "2026-09-01", endDate: "2027-01-20")
        )
        let activity = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: try #require(try await client.classPhotos().selectedClass?.id),
                semesterId: semester.id,
                name: "Leaf Rubbings",
                activityDate: "2026-10-15",
                description: nil,
                category: .art
            )
        )

        // Stage a v2 photo destined for the existing Activity and one destined for a deleted Activity.
        let photoA = tempDir.url.appendingPathComponent("leaf-1.jpg")
        try Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]).write(to: photoA)
        let manifestA = try store.stageFile(
            from: photoA,
            suggestedFilename: "leaf-1.jpg",
            utTypeIdentifier: "public.jpeg",
            destination: .classroomPhoto(activityId: activity.id),
            postNotification: false
        )
        #expect(manifestA.schemaVersion == 2)
        #expect(manifestA.destination == .classroomPhoto(activityId: activity.id))

        let photoB = tempDir.url.appendingPathComponent("deleted-act-photo.heic")
        try Data("heic-deleted-act".utf8).write(to: photoB)
        let manifestB = try store.stageFile(
            from: photoB,
            suggestedFilename: "deleted-act-photo.heic",
            utTypeIdentifier: "public.heic",
            destination: .classroomPhoto(activityId: "nonexistent-deleted-activity"),
            postNotification: false
        )
        #expect(manifestB.destination == .classroomPhoto(activityId: "nonexistent-deleted-activity"))

        let report = await store.ingestPendingItems(into: client)
        #expect(report.quarantinedEntryNames.isEmpty)
        #expect(report.failedItemIds.isEmpty)
        #expect(report.ingestedItems.map(\.filename) == ["Legacy-Worksheet.pdf"])
        #expect(report.ingestedClassroomPhotos.count == 2)
        #expect(report.fallbackUnassignedPhotoIds.count == 1)

        let detail = try await client.photoActivityDetail(activityId: activity.id)
        #expect(detail.photos.map(\.originalFilename) == ["leaf-1.jpg"])

        let unassigned = try await client.unassignedClassroomPhotos()
        #expect(unassigned.map(\.originalFilename) == ["deleted-act-photo.heic"])
        #expect(report.fallbackUnassignedPhotoIds == unassigned.map(\.id))
    }
}
