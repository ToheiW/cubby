import AppIntents
import CubbyAppCore
import CubbyClient
import Foundation
import Testing
import UniformTypeIdentifiers

@MainActor
@Suite("Free-Account iPhone Photo Import (onOpenURL, AppIntents & Graceful No-App-Group)")
struct FreeAccountPhotoImportTests {
    private func makeIsolatedDefaults() -> (defaults: UserDefaults, suiteName: String) {
        let suiteName = "com.cubby.test.import.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        return (defaults, suiteName)
    }

    @Test("onOpenURL routes non-image Documents/Inbox file directly to Cubby Inbox and cleans temp copy")
    func onOpenURLRoutesNonImageToInboxAndCleansTempCopy() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-openurl-pdf")
        defer { tempDir.cleanup() }
        let (defaults, suiteName) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil, // Zero App Groups (Free Personal Team)
            userDefaults: defaults,
            todayOverride: "2026-10-15"
        )
        defer { environment.stopObservingShareStaging() }

        // Simulate iOS copying a shared PDF into Documents/Inbox/.
        let docsInbox = tempDir.url
            .appendingPathComponent("Documents", isDirectory: true)
            .appendingPathComponent("Inbox", isDirectory: true)
        try FileManager.default.createDirectory(at: docsInbox, withIntermediateDirectories: true)
        let inboxPDF = docsInbox.appendingPathComponent("WeChat-Handout.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: inboxPDF)

        await environment.handleIncomingOpenURL(inboxPDF)

        #expect(environment.pendingIncomingPhotoBatch == nil)
        #expect(!FileManager.default.fileExists(atPath: inboxPDF.path))

        let client = try #require(environment.client)
        let inbox = try await client.inbox()
        #expect(inbox.items.map(\.filename) == ["WeChat-Handout.pdf"])
        if case .routedToInbox(let filename, _) = environment.lastOpenURLRoutingOutcome {
            #expect(filename == "WeChat-Handout.pdf")
        } else {
            Issue.record("Expected routedToInbox outcome, got \(String(describing: environment.lastOpenURLRoutingOutcome))")
        }
    }

    @Test("onOpenURL opens Classroom Photos routing sheet for images, respects sticky today Activity, allows 1-tap Inbox switch, and queues CoreML")
    func onOpenURLImageRoutingSheetStickyActivityAndInboxSwitch() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-openurl-images")
        defer { tempDir.cleanup() }
        let (defaults, suiteName) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let stagingStore = ShareStagingStore(
            rootURL: tempDir.url.appendingPathComponent("AppGroup", isDirectory: true),
            darwinNotificationName: "com.cubby.test.\(UUID().uuidString)"
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: stagingStore,
            userDefaults: defaults,
            todayOverride: "2026-10-15"
        )
        defer { environment.stopObservingShareStaging() }

        var queuedCoreMLCalls: [(activityId: String?, photoIds: [String])] = []
        environment.onQueueLocalCoreMLAnalysis = { activityId, photoIds in
            queuedCoreMLCalls.append((activityId, photoIds))
        }

        await environment.bootstrapIfNeeded()
        let client = try #require(environment.client)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let photosStore = try #require(environment.classPhotosStore)
        await photosStore.load()
        _ = try await photosStore.createSemester(
            name: "2026–27 Fall",
            startDate: "2026-09-01",
            endDate: "2027-01-20"
        )
        let leafActivity = try await photosStore.createPhotoActivity(
            name: "Leaf Rubbings",
            activityDate: "2026-10-15",
            category: .art
        )

        // App Group recent-activities snapshot should already include Leaf Rubbings.
        await environment.syncRecentActivitiesSnapshotIfProvisionedAsync()
        let snapshot = stagingStore.readRecentActivitiesSnapshot()
        #expect(snapshot?.activities.map(\.id) == [leafActivity.id])

        // 1. Open first image from Documents/Inbox -> defaults to Classroom Photos (Unassigned since no sticky yet).
        let docsInbox = tempDir.url
            .appendingPathComponent("Documents", isDirectory: true)
            .appendingPathComponent("Inbox", isDirectory: true)
        try FileManager.default.createDirectory(at: docsInbox, withIntermediateDirectories: true)
        let firstPhotoURL = docsInbox.appendingPathComponent("wechat-photo-1.jpg")
        try Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]).write(to: firstPhotoURL)

        await environment.handleIncomingOpenURL(firstPhotoURL)

        // Original Documents/Inbox file cleaned up immediately upon staging.
        #expect(!FileManager.default.fileExists(atPath: firstPhotoURL.path))

        let batch1 = try #require(environment.pendingIncomingPhotoBatch)
        #expect(batch1.destination == .classroomPhotos(activityId: nil))
        #expect(batch1.recentActivities.map(\.id) == [leafActivity.id])
        let stagedTempPath1 = batch1.files[0].stagedURL.path
        #expect(FileManager.default.fileExists(atPath: stagedTempPath1))

        // Select Leaf Rubbings chip and confirm import.
        environment.selectIncomingPhotoDestination(.classroomPhotos(activityId: leafActivity.id))
        try await environment.confirmIncomingPhotoRouting()

        #expect(environment.pendingIncomingPhotoBatch == nil)
        #expect(!FileManager.default.fileExists(atPath: stagedTempPath1))
        #expect(queuedCoreMLCalls.count == 1)
        #expect(queuedCoreMLCalls[0].activityId == leafActivity.id)
        #expect(queuedCoreMLCalls[0].photoIds.count == 1)

        let detail = try await client.photoActivityDetail(activityId: leafActivity.id)
        #expect(detail.photos.map(\.originalFilename) == ["wechat-photo-1.jpg"])

        // App Group snapshot now records sticky last-used Activity for today.
        let updatedSnapshot = stagingStore.readRecentActivitiesSnapshot()
        #expect(updatedSnapshot?.stickyActivityId(forToday: "2026-10-15") == leafActivity.id)

        // 2. Open second image same day -> routing sheet pre-selects sticky Leaf Rubbings.
        let secondPhotoURL = docsInbox.appendingPathComponent("wechat-photo-2.png")
        try Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]).write(to: secondPhotoURL)
        await environment.handleIncomingOpenURL(secondPhotoURL)

        let batch2 = try #require(environment.pendingIncomingPhotoBatch)
        #expect(batch2.destination == .classroomPhotos(activityId: leafActivity.id))
        #expect(batch2.stickyTodayActivityId == leafActivity.id)

        // Switch 1-tap to Cubby Inbox and confirm.
        environment.selectIncomingPhotoDestination(.inbox)
        try await environment.confirmIncomingPhotoRouting()

        let inbox = try await client.inbox()
        #expect(inbox.items.map(\.filename) == ["wechat-photo-2.png"])
        let detailAfterInbox = try await client.photoActivityDetail(activityId: leafActivity.id)
        #expect(detailAfterInbox.photos.count == 1)
    }

    @Test("ImportClassroomPhotosIntent imports IntentFile batches with zero App Groups, sticky default, and deleted-Activity fallback")
    func importClassroomPhotosIntentBatchImportAndFallback() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-appintent-import")
        defer { tempDir.cleanup() }
        let (defaults, suiteName) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil, // Free Personal Team: zero App Groups
            userDefaults: defaults,
            todayOverride: "2026-10-15"
        )
        defer { environment.stopObservingShareStaging() }

        var coreMLTriggers = 0
        environment.onQueueLocalCoreMLAnalysis = { _, _ in
            coreMLTriggers += 1
        }

        await environment.bootstrapIfNeeded()
        let client = try #require(environment.client)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Foxes",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Leo Park"]
            )
        )
        let photosStore = try #require(environment.classPhotosStore)
        await photosStore.load()
        _ = try await photosStore.createSemester(
            name: "2026–27 Fall",
            startDate: "2026-09-01",
            endDate: "2027-01-20"
        )
        let activity = try await photosStore.createPhotoActivity(
            name: "Block Towers",
            activityDate: "2026-10-15",
            category: .ib
        )

        let source1 = tempDir.url.appendingPathComponent("IMG_5001.heic")
        try Data("heic-5001".utf8).write(to: source1)
        let source2 = tempDir.url.appendingPathComponent("IMG_5002.jpg")
        try Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]).write(to: source2)

        let intentFiles = [
            IntentFile(fileURL: source1, filename: "IMG_5001.heic", type: .heic),
            IntentFile(fileURL: source2, filename: "IMG_5002.jpg", type: .jpeg),
        ]

        // 1. No target activity yet -> defaults to Unassigned.
        let firstOutcome = try await ImportClassroomPhotosIntent.execute(
            photos: [intentFiles[0]],
            activity: nil,
            in: environment
        )
        #expect(firstOutcome.importedPhotoIds.count == 1)
        #expect(firstOutcome.resolvedActivityId == nil)
        #expect(coreMLTriggers == 1)

        let unassignedAfterFirst = try await client.unassignedClassroomPhotos()
        #expect(unassignedAfterFirst.map(\.originalFilename) == ["IMG_5001.heic"])

        // 2. Explicit target Activity -> imports into Block Towers and sets sticky today Activity.
        let activityEntity = ClassroomPhotoActivityEntity(
            id: activity.id,
            name: activity.name,
            activityDate: activity.activityDate,
            categoryLabel: activity.category?.label
        )
        let secondOutcome = try await ImportClassroomPhotosIntent.execute(
            photos: intentFiles,
            activity: activityEntity,
            in: environment
        )
        #expect(secondOutcome.importedPhotoIds.count == 2)
        #expect(secondOutcome.resolvedActivityId == activity.id)
        #expect(coreMLTriggers == 2)

        let activityDetail = try await client.photoActivityDetail(activityId: activity.id)
        #expect(Set(activityDetail.photos.map(\.originalFilename)) == ["IMG_5001.heic", "IMG_5002.jpg"])

        // 3. Omitting Activity later today -> defaults to sticky Block Towers.
        let thirdOutcome = try await ImportClassroomPhotosIntent.execute(
            photos: [intentFiles[1]],
            activity: nil,
            in: environment
        )
        #expect(thirdOutcome.resolvedActivityId == activity.id)
        let detailAfterSticky = try await client.photoActivityDetail(activityId: activity.id)
        #expect(detailAfterSticky.photos.count == 3)

        // 4. Stale/deleted Activity target -> safely falls back to Unassigned.
        let deletedEntity = ClassroomPhotoActivityEntity(
            id: "deleted-activity-id",
            name: "Old Activity",
            activityDate: "2026-10-01",
            categoryLabel: nil
        )
        let fallbackOutcome = try await ImportClassroomPhotosIntent.execute(
            photos: [intentFiles[0]],
            activity: deletedEntity,
            in: environment
        )
        #expect(fallbackOutcome.didFallbackToUnassigned)
        #expect(fallbackOutcome.resolvedActivityId == nil)
        let unassignedFinal = try await client.unassignedClassroomPhotos()
        #expect(unassignedFinal.count == 2)
    }
}
