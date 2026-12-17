import CubbyAppCore
import CubbyClient
import Foundation
import SQLite3
import Testing

@MainActor
@Suite("ClassPhotosStore & Photo Coverage Tests")
struct ClassPhotosStoreTests {
    @Test("Quiet active-Semester resolution, zero-Semester creation, and multi-Semester switching")
    func quietActiveSemesterResolutionAndMultiSemesterSwitching() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-semesters")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )

        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()

        #expect(store.hasNoSemesters)
        #expect(!store.hasMultipleSemesters)
        #expect(store.suggestedSemesterName == "2026–27 Fall")
        #expect(!store.hasUnassignedPhotos)

        // Create first Semester (unpaired zero-semester setup)
        let fall = try await store.createSemester(
            name: store.suggestedSemesterName,
            startDate: "2026-09-01",
            endDate: "2027-01-20"
        )
        #expect(!store.hasNoSemesters)
        #expect(!store.hasMultipleSemesters)
        #expect(store.selectedSemester?.id == fall.id)

        // Adding a second Semester surfaces the subtle multi-Semester switcher while staying silent by date
        let spring = try await client.createSemester(
            CreateMobileSemesterInput(
                name: "2026–27 Spring",
                startDate: "2027-02-01",
                endDate: "2027-06-30"
            )
        )
        await store.refresh()
        #expect(store.hasMultipleSemesters)
        #expect(store.selectedSemester?.id == fall.id)

        await store.selectSemester(id: spring.id)
        #expect(store.selectedSemester?.id == spring.id)

        // Fresh store on a Spring date silently auto-selects Spring
        let springStore = ClassPhotosStore(client: client, todayOverride: "2027-03-10")
        await springStore.load()
        #expect(springStore.selectedSemester?.id == spring.id)
    }

    @Test("PhotosPicker staging import, Unassigned visibility/filing, Activity edit, and Set as Cover")
    func photoImportStagingUnassignedFilingActivityEditAndSetAsCover() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-import-cover")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Foxes",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )

        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()
        _ = try await store.createSemester(
            name: "2026–27 Fall",
            startDate: "2026-09-01",
            endDate: "2027-01-20"
        )

        // Stage & import 3 photos into Unassigned -> Unassigned (3) becomes visible
        let unassigned = try await store.stageAndImportPhotos(
            activityId: nil,
            payloads: [
                StagedPhotoPayload(filename: "IMG_001.jpg", data: Data("jpeg-1".utf8)),
                StagedPhotoPayload(filename: "IMG_002.heic", data: Data("heic-2".utf8)),
                StagedPhotoPayload(filename: "IMG_003.jpg", data: Data("jpeg-3".utf8)),
            ]
        )
        #expect(unassigned.count == 3)
        #expect(store.hasUnassignedPhotos)
        #expect(store.unassignedCount == 3)
        for photo in unassigned {
            let path = try #require(photo.localFilePath)
            #expect(FileManager.default.fileExists(atPath: path))
            #expect(path.contains("classroom_photos/photos/"))
        }

        // Create Activity and file 2 unassigned photos into it, delete the 3rd -> Unassigned hides
        let activity = try await store.createPhotoActivity(
            name: "Leaf Rubbings",
            activityDate: "2026-10-15",
            category: .art
        )
        #expect(activity.rosteredCount == 2)
        #expect(activity.photographedCount == 0)
        #expect(activity.missingCount == 2)

        let moveResult = try await store.movePhotos(
            photoIds: [unassigned[0].id, unassigned[1].id],
            toActivityId: activity.id
        )
        #expect(moveResult.movedCount == 2)
        #expect(store.unassignedCount == 1)

        let deletedCount = try await store.deletePhotos(photoIds: [unassigned[2].id])
        #expect(deletedCount == 1)
        #expect(!store.hasUnassignedPhotos)
        #expect(store.unassignedCount == 0)

        // Edit Activity name, date, category
        let edited = try await store.updatePhotoActivity(
            id: activity.id,
            name: "Autumn Leaf Rubbings",
            activityDate: "2026-10-16",
            category: .ib,
            clearCategory: false
        )
        #expect(edited.name == "Autumn Leaf Rubbings")
        #expect(edited.activityDate == "2026-10-16")
        #expect(edited.category == .ib)

        // Set as Cover from a photo inside the Activity
        let coveredFromPhoto = try await store.setActivityCover(
            activityId: activity.id,
            fromPhotoId: unassigned[0].id
        )
        let firstCoverPath = try #require(coveredFromPhoto.coverLocalPath)
        #expect(firstCoverPath.contains("classroom_photos/covers/"))
        #expect(FileManager.default.fileExists(atPath: firstCoverPath))

        // Replace Cover from PhotosPicker bytes & clear Cover
        let coveredFromPicker = try await store.setActivityCover(
            activityId: activity.id,
            filename: "cover_pick.jpg",
            data: Data("picker-cover-bytes".utf8)
        )
        let secondCoverPath = try #require(coveredFromPicker.coverLocalPath)
        #expect(secondCoverPath != firstCoverPath)
        #expect(FileManager.default.fileExists(atPath: secondCoverPath))

        let cleared = try await store.clearActivityCover(activityId: activity.id)
        #expect(cleared.coverLocalPath == nil)
    }

    @Test("Manual photo tags never bump photo_count, Sync count raises upward only, and Parent Album tracks group coverage")
    func manualTagsUpwardSyncAndEphemeralParentAlbumGroupCoverage() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-coverage-parent")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Owls",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park", "Zoe Lin"]
            )
        )

        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()
        _ = try await store.createSemester(name: "2026–27 Fall")

        let activity = try await store.createPhotoActivity(
            name: "Clay Bowls",
            activityDate: "2026-10-15",
            category: .art
        )

        let photos = try await store.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [
                StagedPhotoPayload(filename: "group_maya_leo.jpg", data: Data("group-photo".utf8)),
                StagedPhotoPayload(filename: "solo_zoe.jpg", data: Data("zoe-photo".utf8)),
                StagedPhotoPayload(filename: "solo_maya.jpg", data: Data("maya-photo".utf8)),
                StagedPhotoPayload(filename: "extra_maya.jpg", data: Data("extra-photo".utf8)),
            ]
        )

        var detail = try await store.loadActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(detail.roster.first(where: { $0.shortName == "Leo" }))
        let zoe = try #require(detail.roster.first(where: { $0.shortName == "Zoe" }))

        // Tag group photo (Maya + Leo), solo Zoe, solo Maya -> manual counts MUST remain 0
        _ = try await store.setPhotoTag(photoId: photos[0].id, studentId: maya.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[0].id, studentId: leo.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[1].id, studentId: zoe.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[2].id, studentId: maya.studentId, tagged: true)

        detail = try await store.loadActivityDetail(activityId: activity.id)
        #expect(detail.roster.allSatisfy { $0.photoCount == 0 })

        // Manually set Leo to 4 (higher than his 1 tagged photo); Maya stays 0 (missing-first!)
        detail = try await store.setStudentPhotoCount(
            activityId: activity.id,
            studentId: leo.studentId,
            photoCount: 4
        )
        // Missing students (Maya, Zoe) appear before photographed student (Leo)
        #expect(!detail.roster[0].isPhotographed)
        #expect(!detail.roster[1].isPhotographed)
        #expect(detail.roster[2].studentId == leo.studentId)
        #expect(detail.roster[2].photoCount == 4)

        // Upward-only Sync count ↑ raises Maya (0 -> 2) and Zoe (0 -> 1) while keeping Leo at 4
        let synced = try await store.syncTagCounts(activityId: activity.id)
        #expect(synced.updatedStudentCount == 2)
        detail = synced.detail
        let mayaSynced = try #require(detail.roster.first(where: { $0.studentId == maya.studentId }))
        let leoSynced = try #require(detail.roster.first(where: { $0.studentId == leo.studentId }))
        let zoeSynced = try #require(detail.roster.first(where: { $0.studentId == zoe.studentId }))
        #expect(mayaSynced.photoCount == 2)
        #expect(leoSynced.photoCount == 4)
        #expect(zoeSynced.photoCount == 1)

        // Ephemeral "Pick for Parents" coverage across group photos
        var parentSelection = ParentAlbumSelection()
        parentSelection.begin()
        var coverage = parentSelection.coverage(photos: detail.photos, roster: detail.roster)
        #expect(coverage.selectedPhotoCount == 0)
        #expect(coverage.coveredTaggedCount == 0)
        #expect(coverage.totalTaggedCount == 3)
        #expect(coverage.uncoveredTaggedStudentIds.count == 3)
        #expect(coverage.shareFileURLs.isEmpty)

        // Selecting the group photo immediately covers BOTH Maya and Leo; only Zoe remains uncovered
        parentSelection.toggle(photoId: photos[0].id)
        coverage = parentSelection.coverage(photos: detail.photos, roster: detail.roster)
        #expect(coverage.selectedPhotoCount == 1)
        #expect(coverage.coveredStudentIds == Set([maya.studentId, leo.studentId]))
        #expect(coverage.uncoveredTaggedStudentIds == [zoe.studentId])
        #expect(!coverage.allTaggedStudentsCovered)
        #expect(coverage.shareFileURLs.count == 1)

        // Selecting Zoe's photo covers all 3 photographed kids and exposes 2 file URLs for Share Sheet
        parentSelection.toggle(photoId: photos[1].id)
        coverage = parentSelection.coverage(photos: detail.photos, roster: detail.roster)
        #expect(coverage.selectedPhotoCount == 2)
        #expect(coverage.coveredTaggedCount == 3)
        #expect(coverage.uncoveredTaggedStudentIds.isEmpty)
        #expect(coverage.allTaggedStudentsCovered)
        #expect(coverage.shareFileURLs.count == 2)

        // Exiting mode discards ephemeral selection cleanly
        parentSelection.end()
        #expect(!parentSelection.isActive)
        #expect(parentSelection.selectedPhotoIds.isEmpty)

        // Optional ★ Report toggle + 4th-photo confirmation
        for photo in photos.prefix(3) {
            let out = try await store.selectPhotoForReport(
                studentId: maya.studentId,
                photoId: photo.id,
                confirmFourthPhoto: false
            )
            #expect(out == .selected(clearedDone: false))
        }
        let fourth = try await store.selectPhotoForReport(
            studentId: maya.studentId,
            photoId: photos[3].id,
            confirmFourthPhoto: false
        )
        #expect(fourth == .needsFourthPhotoConfirmation(activityId: activity.id, currentCount: 3))

        let confirmed = try await store.selectPhotoForReport(
            studentId: maya.studentId,
            photoId: photos[3].id,
            confirmFourthPhoto: true
        )
        #expect(confirmed == .selected(clearedDone: false))
    }

    @Test("Roster Student Detail read-only enrolment + category counts and post-sync ClassPhotosStore refresh")
    func rosterReadOnlyPhotoSummaryAndPostSyncRefresh() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-sync-roster")
        defer { tempDir.cleanup() }

        let env = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: tempDir.url),
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: StubOperateSyncGateway(),
            geminiTransport: StubOperateGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            todayOverride: "2026-10-15"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        let client = try #require(env.client)
        let classStore = try #require(env.classStore)
        let photosStore = try #require(env.classPhotosStore)
        let syncStore = try #require(env.syncStore)

        #expect(photosStore.hasNoClasses)

        // Simulate LAN sync writing Class, Semester, Activities, coverage counts, and face enrolment
        let createdClass = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Synced",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        let sem = try await client.createSemester(
            CreateMobileSemesterInput(
                name: "2026–27 Fall",
                startDate: "2026-09-01",
                endDate: "2027-01-20"
            )
        )
        let engAct = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: createdClass.id,
                semesterId: sem.id,
                name: "Story Circle",
                activityDate: "2026-10-10",
                description: nil,
                category: .english
            )
        )
        let artAct = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: createdClass.id,
                semesterId: sem.id,
                name: "Watercolors",
                activityDate: "2026-10-14",
                description: nil,
                category: .art
            )
        )

        let engDetail = try await client.photoActivityDetail(activityId: engAct.id)
        let maya = try #require(engDetail.roster.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(engDetail.roster.first(where: { $0.shortName == "Leo" }))
        _ = try await client.setActivityStudentPhotoCount(
            activityId: engAct.id,
            studentId: maya.studentId,
            photoCount: 2
        )
        _ = try await client.setActivityStudentPhotoCount(
            activityId: artAct.id,
            studentId: maya.studentId,
            photoCount: 1
        )

        // Seed synced face_consent = 1 and 2 face_references for Maya in vault.db
        try seedFaceEnrolmentSQLite(
            vaultURL: client.vaultURL,
            studentId: maya.studentId,
            referenceCount: 2
        )
        try await client.reloadVault()

        // Fire SyncStore completion callback and verify ClassPhotosStore refreshes automatically
        syncStore.onVaultDidSync?()
        await env.refreshAllOpenStores()

        #expect(!photosStore.hasNoClasses)
        #expect(photosStore.selectedSemester?.id == sem.id)
        #expect(photosStore.activities.count == 2)

        // Verify Roster Student Detail read-only enrolment & Semester category counts
        let mayaTimeline = try await classStore.loadStudentTimeline(studentId: maya.studentId)
        #expect(mayaTimeline.photoSummary.faceConsent)
        #expect(mayaTimeline.photoSummary.faceReferenceCount == 2)
        #expect(mayaTimeline.photoSummary.semesterName == "2026–27 Fall")
        #expect(mayaTimeline.photoSummary.englishPhotographedCount == 1)
        #expect(mayaTimeline.photoSummary.ibPhotographedCount == 0)
        #expect(mayaTimeline.photoSummary.artPhotographedCount == 1)

        let leoTimeline = try await classStore.loadStudentTimeline(studentId: leo.studentId)
        #expect(!leoTimeline.photoSummary.faceConsent)
        #expect(leoTimeline.photoSummary.faceReferenceCount == 0)
        #expect(leoTimeline.photoSummary.englishPhotographedCount == 0)
    }

    @Test("Offloaded and Pruned PhotoFileState preserve metadata/cover/tags/report badge while disabling image-only actions")
    func offloadedAndPrunedPhotoFileStatePlaceholdersAndDisabledActions() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-filestate-ux")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Maples",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )

        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()
        _ = try await store.createSemester(
            name: "2025–26 Fall",
            startDate: "2025-09-01",
            endDate: "2026-01-20"
        )
        let activity = try await store.createPhotoActivity(
            name: "Clay Sculpting",
            activityDate: "2025-10-15",
            category: .art
        )
        _ = try await store.setActivityCover(
            activityId: activity.id,
            filename: "cover.jpg",
            data: Data("cover-bytes".utf8)
        )

        let imported = try await store.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [
                StagedPhotoPayload(filename: "available_01.jpg", data: Data("avail".utf8)),
                StagedPhotoPayload(filename: "offloaded_02.jpg", data: Data("offload".utf8)),
                StagedPhotoPayload(filename: "pruned_03.jpg", data: Data("prune".utf8)),
            ]
        )
        var detail = try await store.loadActivityDetail(activityId: activity.id)
        let maya = try #require(detail.roster.first(where: { $0.shortName == "Maya" }))

        // Tag, set roster count, and star offloaded + pruned photos before their files are removed.
        for p in imported {
            _ = try await store.setPhotoTag(photoId: p.id, studentId: maya.studentId, tagged: true)
            _ = try await store.selectPhotoForReport(
                studentId: maya.studentId,
                photoId: p.id,
                confirmFourthPhoto: false
            )
        }
        _ = try await store.setStudentPhotoCount(
            activityId: activity.id,
            studentId: maya.studentId,
            photoCount: 3
        )

        // Make photo 2 Offloaded (unlink file, file_pruned = 0) and photo 3 Pruned (file_pruned = 1 + unlink).
        let offloadedPath = try #require(imported[1].localFilePath)
        try FileManager.default.removeItem(atPath: offloadedPath)
        let prunedPath = try #require(imported[2].localFilePath)
        try FileManager.default.removeItem(atPath: prunedPath)
        try executePhotosSQLite(
            ["UPDATE classroom_photos SET file_pruned = 1 WHERE id = '\(imported[2].id)';"],
            vaultURL: client.vaultURL
        )
        try await client.reloadVault()

        detail = try await store.loadActivityDetail(activityId: activity.id)
        #expect(detail.activity.coverLocalPath != nil)
        #expect(detail.roster.first(where: { $0.studentId == maya.studentId })?.photoCount == 3)

        let pAvail = try #require(detail.photos.first(where: { $0.id == imported[0].id }))
        let pOffloaded = try #require(detail.photos.first(where: { $0.id == imported[1].id }))
        let pPruned = try #require(detail.photos.first(where: { $0.id == imported[2].id }))

        #expect(pAvail.fileState == .available)
        #expect(pOffloaded.fileState == .offloaded)
        #expect(pPruned.fileState == .pruned)

        // Metadata (filename, tags, ★ Report badge) remains intact on offloaded and pruned photos.
        #expect(pOffloaded.originalFilename == "offloaded_02.jpg")
        #expect(pOffloaded.tags.map(\.studentId) == [maya.studentId])
        #expect(pOffloaded.reportSelectedStudentIds == [maya.studentId])
        #expect(pPruned.originalFilename == "pruned_03.jpg")
        #expect(pPruned.tags.map(\.studentId) == [maya.studentId])
        #expect(pPruned.reportSelectedStudentIds == [maya.studentId])

        // Verify calm placeholder copy & disabled image-only actions.
        let availCap = store.actionAvailability(for: pAvail)
        #expect(availCap.canShare && availCap.canPickForParents && availCap.canSetAsCover && availCap.canRunFaceAnalysis)
        #expect(availCap.placeholderTitle == nil)

        let offloadedCap = store.actionAvailability(for: pOffloaded)
        #expect(!offloadedCap.canShare && !offloadedCap.canPickForParents && !offloadedCap.canSetAsCover && !offloadedCap.canRunFaceAnalysis)
        #expect(offloadedCap.placeholderTitle == "Archived on MacBook")

        let prunedCap = store.actionAvailability(for: pPruned)
        #expect(!prunedCap.canShare && !prunedCap.canPickForParents && !prunedCap.canSetAsCover && !prunedCap.canRunFaceAnalysis)
        #expect(prunedCap.placeholderTitle == "Archived externally")

        // Mixed activity still allows Pick for Parents & Face Analysis for available photo, while refusing non-available tiles.
        #expect(store.canPickForParents(photos: detail.photos))
        #expect(store.canRunFaceAnalysis(photos: detail.photos))

        var parentSelection = ParentAlbumSelection()
        parentSelection.begin()
        parentSelection.toggle(photo: pOffloaded)
        parentSelection.toggle(photo: pPruned)
        #expect(parentSelection.selectedPhotoIds.isEmpty)
        parentSelection.toggle(photo: pAvail)
        #expect(parentSelection.selectedPhotoIds == [pAvail.id])

        // Once the remaining photo is also offloaded, Pick for Parents & Face Analysis disable cleanly.
        try FileManager.default.removeItem(atPath: try #require(pAvail.localFilePath))
        let allUnavailableDetail = try await store.loadActivityDetail(activityId: activity.id)
        #expect(!store.canPickForParents(photos: allUnavailableDetail.photos))
        #expect(!store.canRunFaceAnalysis(photos: allUnavailableDetail.photos))
    }

    @Test("Duplicate photos in the same activity are skipped on import and move")
    func duplicatePhotosInSameActivityAreSkippedOnImportAndMove() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-duplicates")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Owls",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )

        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()
        _ = try await store.createSemester(name: "2026–27 Fall")

        let activityA = try await store.createPhotoActivity(
            name: "Leaf Prints",
            activityDate: "2026-10-15",
            category: .art
        )
        let activityB = try await store.createPhotoActivity(
            name: "Story Circle",
            activityDate: "2026-10-16",
            category: .english
        )

        let sharedBytes = Data("identical-classroom-photo-bytes".utf8)
        let firstBatch = try await store.stageAndImportPhotos(
            activityId: activityA.id,
            payloads: [
                StagedPhotoPayload(filename: "leaf_1.jpg", data: sharedBytes),
                StagedPhotoPayload(filename: "leaf_1_copy.jpg", data: sharedBytes),
                StagedPhotoPayload(filename: "leaf_2.jpg", data: Data("unique-classroom-photo-bytes".utf8)),
            ]
        )
        #expect(firstBatch.count == 2)

        let secondBatch = try await store.stageAndImportPhotos(
            activityId: activityA.id,
            payloads: [StagedPhotoPayload(filename: "leaf_again.jpg", data: sharedBytes)]
        )
        #expect(secondBatch.isEmpty)

        // Same photo is still allowed in a different activity and in Unassigned.
        let inB = try await store.stageAndImportPhotos(
            activityId: activityB.id,
            payloads: [StagedPhotoPayload(filename: "leaf_in_b.jpg", data: sharedBytes)]
        )
        #expect(inB.count == 1)

        // Moving an identical photo into activityA is skipped and reports skippedDuplicateCount.
        let moveResult = try await store.movePhotos(photoIds: [inB[0].id], toActivityId: activityA.id)
        #expect(moveResult.movedCount == 0)
        #expect(moveResult.skippedDuplicateCount == 1)

        let detailB = try await store.loadActivityDetail(activityId: activityB.id)
        #expect(detailB.photos.count == 1)
    }

    @Test("Pick for Parents groups photos by student in stable rows with group-photo cross-coverage and uncovered-only filter")
    func pickForParentsGroupedStudentRowsAndCompanionLabels() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-photos-parent-rows")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Chloe Wu", "Noah Kim", "Emma Patel", "Liam Chen"]
            )
        )

        let store = ClassPhotosStore(client: client, todayOverride: "2026-10-15")
        await store.load()
        _ = try await store.createSemester(name: "2026–27 Fall")

        let activity = try await store.createPhotoActivity(
            name: "Autumn Leaf Rubbings",
            activityDate: "2026-10-14",
            category: .art
        )

        let photos = try await store.stageAndImportPhotos(
            activityId: activity.id,
            payloads: [
                StagedPhotoPayload(filename: "group_chloe_noah.jpg", data: Data("p1".utf8)),
                StagedPhotoPayload(filename: "solo_emma.jpg", data: Data("p2".utf8)),
                StagedPhotoPayload(filename: "group_all_three.jpg", data: Data("p3".utf8)),
                StagedPhotoPayload(filename: "scene_untagged.jpg", data: Data("p4".utf8)),
            ]
        )

        var detail = try await store.loadActivityDetail(activityId: activity.id)
        let chloe = try #require(detail.roster.first(where: { $0.shortName == "Chloe" }))
        let noah = try #require(detail.roster.first(where: { $0.shortName == "Noah" }))
        let emma = try #require(detail.roster.first(where: { $0.shortName == "Emma" }))
        let liam = try #require(detail.roster.first(where: { $0.shortName == "Liam" }))

        // Tag p0: Chloe + Noah; p1: Emma; p2: Chloe + Noah + Emma; p3: untagged; Liam has 0 tags
        _ = try await store.setPhotoTag(photoId: photos[0].id, studentId: chloe.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[0].id, studentId: noah.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[1].id, studentId: emma.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[2].id, studentId: chloe.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[2].id, studentId: noah.studentId, tagged: true)
        _ = try await store.setPhotoTag(photoId: photos[2].id, studentId: emma.studentId, tagged: true)

        detail = try await store.loadActivityDetail(activityId: activity.id)

        var selection = ParentAlbumSelection()
        selection.begin()
        selection.toggle(photoId: photos[0].id) // Covers Chloe + Noah; Emma still uncovered

        // Initial row order puts uncovered (Emma) first, then covered (Chloe, Noah) alphabetically
        let rowOrder = selection.initialRowStudentOrder(photos: detail.photos, roster: detail.roster)
        #expect(rowOrder == [emma.studentId, chloe.studentId, noah.studentId])

        let grouped = selection.groupedRows(
            photos: detail.photos,
            roster: detail.roster,
            rowOrder: rowOrder
        )
        #expect(grouped.studentRows.map(\.id) == [emma.studentId, chloe.studentId, noah.studentId])
        #expect(grouped.studentRows[0].pickedCount == 0)
        #expect(!grouped.studentRows[0].isCovered)
        #expect(grouped.studentRows[1].pickedCount == 1)
        #expect(grouped.studentRows[1].isCovered)
        #expect(grouped.studentRows[2].pickedCount == 1)
        #expect(grouped.studentRows[2].isCovered)
        #expect(grouped.untaggedPhotos.map(\.id) == [photos[3].id])
        #expect(grouped.untaggedStudents.map(\.studentId) == [liam.studentId])

        // Filtering uncoveredOnly shows only Emma
        let uncoveredOnly = selection.groupedRows(
            photos: detail.photos,
            roster: detail.roster,
            rowOrder: rowOrder,
            uncoveredOnly: true
        )
        #expect(uncoveredOnly.studentRows.map(\.id) == [emma.studentId])

        // Picking Emma's solo photo covers Emma while keeping the locked rowOrder stable
        selection.toggle(photoId: photos[1].id)
        let afterEmma = selection.groupedRows(
            photos: detail.photos,
            roster: detail.roster,
            rowOrder: rowOrder
        )
        #expect(afterEmma.studentRows.map(\.id) == [emma.studentId, chloe.studentId, noah.studentId])
        #expect(afterEmma.studentRows.allSatisfy { $0.isCovered })

        // Companion labels for 2-student and 3-student group shots
        let p0 = try #require(detail.photos.first(where: { $0.id == photos[0].id }))
        let p1 = try #require(detail.photos.first(where: { $0.id == photos[1].id }))
        let p2 = try #require(detail.photos.first(where: { $0.id == photos[2].id }))
        #expect(ParentAlbumSelection.companionNamesLabel(in: p0, excluding: chloe.studentId) == "with Noah")
        #expect(ParentAlbumSelection.companionNamesLabel(in: p1, excluding: emma.studentId) == nil)
        let threeLabel = try #require(ParentAlbumSelection.companionNamesLabel(in: p2, excluding: chloe.studentId))
        #expect(threeLabel.hasPrefix("with "))
        #expect(threeLabel.hasSuffix(" +1"))
    }
}

private func executePhotosSQLite(_ statements: [String], vaultURL: URL) throws {
    let dbPath = vaultURL.appendingPathComponent("vault.db").path
    var db: OpaquePointer?
    guard sqlite3_open(dbPath, &db) == SQLITE_OK, let db else {
        throw NSError(domain: "ClassPhotosStoreTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to open vault.db"])
    }
    defer { sqlite3_close(db) }
    for sql in statements {
        var errMsg: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
        if rc != SQLITE_OK {
            let message = errMsg.map { String(cString: $0) } ?? "SQLite error \(rc)"
            sqlite3_free(errMsg)
            throw NSError(domain: "ClassPhotosStoreTests", code: Int(rc), userInfo: [NSLocalizedDescriptionKey: message])
        }
    }
}

private func seedFaceEnrolmentSQLite(
    vaultURL: URL,
    studentId: String,
    referenceCount: Int
) throws {
    let dbPath = vaultURL.appendingPathComponent("vault.db").path
    var db: OpaquePointer?
    guard sqlite3_open(dbPath, &db) == SQLITE_OK, let db else {
        throw NSError(domain: "ClassPhotosStoreTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to open vault.db"])
    }
    defer { sqlite3_close(db) }

    var statements = [
        "UPDATE students SET face_consent = 1 WHERE id = '\(studentId)';"
    ]
    for i in 0..<referenceCount {
        let refId = "ref-\(studentId)-\(i)"
        statements.append("""
        INSERT INTO face_references (
            id, student_id, photo_id, enrolment_relative_path, enrolment_sha256,
            enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at
        ) VALUES (
            '\(refId)', '\(studentId)', NULL, 'classroom_photos/enrolments/\(refId)/ref.jpg', 'deadbeef',
            1024, 0.1, 0.1, 0.3, 0.3, '2026-10-14T10:00:00Z'
        );
        """)
    }

    for sql in statements {
        var errMsg: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
        if rc != SQLITE_OK {
            let message = errMsg.map { String(cString: $0) } ?? "SQLite error \(rc)"
            sqlite3_free(errMsg)
            throw NSError(domain: "ClassPhotosStoreTests", code: Int(rc), userInfo: [NSLocalizedDescriptionKey: message])
        }
    }
}
