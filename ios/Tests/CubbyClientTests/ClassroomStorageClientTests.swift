import CubbyClient
import Foundation
import Testing

@Suite("CubbyClient Classroom Storage, Offload Guard, PhotoFileState & Clear Local FaceCache")
struct ClassroomStorageClientTests {
    @Test func `reports classroom storage summary, enforces unpaired offload refusal, exposes fileState, and clears FaceCache`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-storage-client")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        let faceCacheURL = tempDir.url
            .appendingPathComponent("FaceCache", isDirectory: true)
            .appendingPathComponent("face_cache.db")

        let client = try await CubbyClient.openOrCreate(at: vaultURL, faceCacheURL: faceCacheURL)

        let classroom = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Cedar",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let semester = try await client.createSemester(
            CreateMobileSemesterInput(
                name: "2026–27 Fall",
                startDate: "2026-09-01",
                endDate: "2027-01-20"
            )
        )
        let activity = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: classroom.id,
                semesterId: semester.id,
                name: "Nature Walk",
                activityDate: "2026-10-12",
                description: nil,
                category: .ib
            )
        )

        let imported = try await client.importClassroomPhotos(
            activityId: activity.id,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "walk_01.jpg",
                    bytes: Data(repeating: 0xAB, count: 4096),
                    capturedAt: nil
                ),
            ]
        )
        let photo = try #require(imported.first)
        #expect(photo.fileState == .available)
        #expect(!photo.filePruned)
        #expect(!photo.isMissing)

        let unassigned = try await client.importClassroomPhotos(
            activityId: nil,
            bytes: [
                ImportMobileClassroomPhotoBytesInput(
                    filename: "loose_01.jpg",
                    bytes: Data(repeating: 0xCD, count: 1024),
                    capturedAt: nil
                ),
            ]
        )
        #expect(unassigned.count == 1)
        #expect(unassigned[0].fileState == .available)

        // Record a photo face state entry so FaceCache has rows to clear.
        try await client.markPhotoFaceUnreadable(
            photoId: photo.id,
            modelId: "coreml-mobilefacenet-v1",
            reason: "test unreadable"
        )

        let summary = try await client.classroomStorageSummary()
        #expect(summary.semesters.count == 1)
        let semSummary = try #require(summary.semesters.first)
        #expect(semSummary.semesterId == semester.id)
        #expect(semSummary.totalPhotoCount == 1)
        #expect(semSummary.onDiskPhotoCount == 1)
        #expect(semSummary.offloadedPhotoCount == 0)
        #expect(semSummary.prunedPhotoCount == 0)
        #expect(semSummary.onDiskBytes == 4096)
        #expect(summary.unassignedPhotoCount == 1)
        #expect(summary.unassignedBytes == 1024)
        #expect(summary.faceCacheBytes > 0)

        // Unpaired device must be refused by the mobile offload safety guard.
        let eligibility = try await client.checkMobileOffloadEligibility()
        #expect(!eligibility.eligible)
        #expect(eligibility.reasons == [.notPaired])

        await #expect(throws: CubbyFfiError.self) {
            _ = try await client.offloadArchivedSemesterPhotos(semesterId: nil)
        }

        // Clearing local FaceCache purges cached state rows and leaves Vault photos intact.
        let cleared = try await client.clearLocalFaceCache()
        #expect(cleared.deletedPhotoStateCount >= 1)
        #expect(cleared.bytesBefore >= cleared.bytesAfter)

        // Removing the local file directly flips MobileClassroomPhoto.fileState to .offloaded.
        let localPath = try #require(photo.localFilePath)
        try FileManager.default.removeItem(atPath: localPath)

        let detailAfterUnlink = try await client.photoActivityDetail(activityId: activity.id)
        let offloadedPhoto = try #require(detailAfterUnlink.photos.first)
        #expect(offloadedPhoto.fileState == .offloaded)
        #expect(!offloadedPhoto.filePruned)
        #expect(offloadedPhoto.isMissing)
        #expect(offloadedPhoto.localFilePath == nil)
    }
}
