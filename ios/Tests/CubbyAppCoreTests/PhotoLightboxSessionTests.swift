import CoreGraphics
import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("Photo Lightbox Session & Zoom Math")
struct PhotoLightboxSessionTests {
    private static func makeBox(x: Double, y: Double, w: Double = 0.2, h: Double = 0.2) -> MobileNormalizedFaceBox {
        MobileNormalizedFaceBox(x: x, y: y, w: w, h: h)
    }

    private static func makePhoto(
        id: String,
        fileState: MobilePhotoFileState = .available,
        tags: [MobilePhotoTag] = []
    ) -> MobileClassroomPhoto {
        MobileClassroomPhoto(
            id: id,
            activityId: "act-1",
            localFilePath: fileState == .available ? "/tmp/\(id).jpg" : nil,
            isMissing: fileState != .available,
            fileState: fileState,
            filePruned: fileState == .pruned,
            originalFilename: "\(id).jpg",
            sizeBytes: 1024,
            capturedAt: nil,
            createdAt: "2026-09-01T10:00:00Z",
            updatedAt: "2026-09-01T10:00:00Z",
            tags: tags,
            reportSelectedStudentIds: []
        )
    }

    private static func makeSuggestion(
        photoId: String,
        faceId: String,
        studentId: String,
        shortName: String,
        box: MobileNormalizedFaceBox = makeBox(x: 0.3, y: 0.2)
    ) -> MobileActivityFaceSuggestion {
        MobileActivityFaceSuggestion(
            photoId: photoId,
            faceId: faceId,
            faceBox: box,
            studentId: studentId,
            studentShortName: shortName,
            studentFullName: "\(shortName) Student",
            score: 0.88,
            margin: 0.35
        )
    }

    private static func makeReview(
        photoId: String,
        faceId: String,
        candidateId: String = "stu-2",
        candidateName: String = "Leo",
        box: MobileNormalizedFaceBox = makeBox(x: 0.6, y: 0.3)
    ) -> MobileActivityReviewQueueItem {
        MobileActivityReviewQueueItem(
            photoId: photoId,
            faceId: faceId,
            faceBox: box,
            candidates: [
                MobileFaceMatchCandidate(
                    studentId: candidateId,
                    studentShortName: candidateName,
                    studentFullName: "\(candidateName) Student",
                    score: 0.68
                )
            ]
        )
    }

    private static func makeConfirmedTag(
        photoId: String = "p1",
        studentId: String,
        shortName: String,
        box: MobileNormalizedFaceBox = makeBox(x: 0.1, y: 0.2)
    ) -> MobilePhotoTag {
        MobilePhotoTag(
            photoId: photoId,
            studentId: studentId,
            studentShortName: shortName,
            studentFullName: "\(shortName) Student",
            source: .faceChip,
            faceBox: box
        )
    }

    @Test("Review mode scopes initial photo queue to analysable photos with pending faces")
    func reviewModeScopesQueueAndSkipsUnavailablePhotos() {
        let p1 = Self.makePhoto(id: "p1")
        let p2 = Self.makePhoto(id: "p2")
        let p3Offloaded = Self.makePhoto(id: "p3", fileState: .offloaded)
        let p4 = Self.makePhoto(id: "p4")

        let suggestionsByPhoto: [String: [MobileActivityFaceSuggestion]] = [
            "p2": [Self.makeSuggestion(photoId: "p2", faceId: "f2", studentId: "s1", shortName: "Mia")],
            "p3": [Self.makeSuggestion(photoId: "p3", faceId: "f3", studentId: "s1", shortName: "Mia")],
        ]
        let reviewQueue: [MobileActivityReviewQueueItem] = [
            Self.makeReview(photoId: "p4", faceId: "f4")
        ]

        let reviewIds = PhotoLightboxSession.initialPhotoIds(
            mode: .reviewFaces,
            displayedPhotos: [p1, p2, p3Offloaded, p4],
            canAnalyzePhoto: { $0.fileState == .available },
            suggestionsByPhoto: suggestionsByPhoto,
            reviewQueue: reviewQueue
        )
        #expect(reviewIds == ["p2", "p4"])

        let browseIds = PhotoLightboxSession.initialPhotoIds(
            mode: .browse(initialPhotoId: "p1"),
            displayedPhotos: [p1, p2, p3Offloaded, p4],
            canAnalyzePhoto: { $0.fileState == .available },
            suggestionsByPhoto: suggestionsByPhoto,
            reviewQueue: reviewQueue
        )
        #expect(browseIds == ["p1", "p2", "p3", "p4"])
    }

    @Test("Face boxes order pending items before confirmed tags and auto-select first pending face")
    func faceBoxesPrioritizePendingAndDefaultToFit() {
        let confirmed = Self.makeConfirmedTag(studentId: "s-ava", shortName: "Ava")
        let photo = Self.makePhoto(id: "p1", tags: [confirmed])
        let sug = Self.makeSuggestion(photoId: "p1", faceId: "f-mia", studentId: "s-mia", shortName: "Mia")
        let rev = Self.makeReview(photoId: "p1", faceId: "f-leo")

        let boxes = PhotoLightboxSession.faceBoxes(
            for: photo,
            canRunFaceAnalysis: true,
            suggestions: [sug],
            reviews: [rev]
        )

        #expect(boxes.count == 3)
        #expect(boxes[0].isPending == true)
        #expect(boxes[1].isPending == true)
        #expect(boxes[2].isPending == false)

        let session = PhotoLightboxSession(
            mode: .browse(initialPhotoId: "p1"),
            photoIds: ["p1"],
            initialPhotoId: "p1",
            initialBoxes: boxes
        )
        #expect(session.selectedFaceBoxId == boxes[0].id)
        #expect(session.isFocusedOnFace == false)
        #expect(session.isChromeHidden == false)
    }

    @Test("Review mode auto-advances across faces and photos until review complete")
    func reviewModeAutoAdvancesAcrossPhotos() {
        let sug1 = Self.makeSuggestion(photoId: "p1", faceId: "f1", studentId: "s1", shortName: "Mia")
        let rev1 = Self.makeReview(photoId: "p1", faceId: "f2")
        let rev2 = Self.makeReview(photoId: "p2", faceId: "f3")

        let p1 = Self.makePhoto(id: "p1")
        let p2 = Self.makePhoto(id: "p2")

        let p1InitialBoxes = PhotoLightboxSession.faceBoxes(
            for: p1, canRunFaceAnalysis: true, suggestions: [sug1], reviews: [rev1]
        )
        let p2Boxes = PhotoLightboxSession.faceBoxes(
            for: p2, canRunFaceAnalysis: true, suggestions: [], reviews: [rev2]
        )

        var session = PhotoLightboxSession(
            mode: .reviewFaces,
            photoIds: ["p1", "p2"],
            initialPhotoId: "p1",
            initialBoxes: p1InitialBoxes
        )
        #expect(session.selectedFaceBoxId == InteractiveFaceBoxItem.suggestion(sug1).id)

        // Resolve face 1 on p1 -> should advance to face 2 on p1
        let p1Remaining = PhotoLightboxSession.faceBoxes(
            for: p1, canRunFaceAnalysis: true, suggestions: [], reviews: [rev1]
        )
        session.advanceAfterResolvingFace(
            currentPhotoBoxes: p1Remaining,
            nextPendingPhotoId: "p2",
            nextPendingPhotoBoxes: p2Boxes
        )
        #expect(session.currentPhotoId == "p1")
        #expect(session.selectedFaceBoxId == InteractiveFaceBoxItem.review(rev1).id)
        #expect(session.isReviewComplete == false)

        // Resolve face 2 on p1 -> should auto-advance to p2's pending face
        session.advanceAfterResolvingFace(
            currentPhotoBoxes: [],
            nextPendingPhotoId: "p2",
            nextPendingPhotoBoxes: p2Boxes
        )
        #expect(session.currentPhotoId == "p2")
        #expect(session.selectedFaceBoxId == InteractiveFaceBoxItem.review(rev2).id)
        #expect(session.isReviewComplete == false)

        // Resolve last face on p2 -> marks review complete
        session.advanceAfterResolvingFace(
            currentPhotoBoxes: [],
            nextPendingPhotoId: nil,
            nextPendingPhotoBoxes: []
        )
        #expect(session.isReviewComplete == true)
        #expect(session.selectedFaceBoxId == nil)
    }

    @Test("Browse mode auto-advances within current photo but stays on photo when done")
    func browseModeStaysOnPhotoAfterLastFace() {
        let sug1 = Self.makeSuggestion(photoId: "p1", faceId: "f1", studentId: "s1", shortName: "Mia")
        let rev2 = Self.makeReview(photoId: "p2", faceId: "f2")
        let p1 = Self.makePhoto(id: "p1")
        let p2 = Self.makePhoto(id: "p2")

        let p1Boxes = PhotoLightboxSession.faceBoxes(
            for: p1, canRunFaceAnalysis: true, suggestions: [sug1], reviews: []
        )
        let p2Boxes = PhotoLightboxSession.faceBoxes(
            for: p2, canRunFaceAnalysis: true, suggestions: [], reviews: [rev2]
        )

        var session = PhotoLightboxSession(
            mode: .browse(initialPhotoId: "p1"),
            photoIds: ["p1", "p2"],
            initialPhotoId: "p1",
            initialBoxes: p1Boxes
        )

        session.advanceAfterResolvingFace(
            currentPhotoBoxes: [],
            nextPendingPhotoId: "p2",
            nextPendingPhotoBoxes: p2Boxes
        )

        #expect(session.currentPhotoId == "p1")
        #expect(session.selectedFaceBoxId == nil)
        #expect(session.isReviewComplete == false)
    }

    @Test("Face cycling wraps cleanly and empty tap deselects before toggling chrome")
    func faceCyclingAndSafeEmptyTap() {
        let sug = Self.makeSuggestion(photoId: "p1", faceId: "f1", studentId: "s1", shortName: "Mia")
        let rev = Self.makeReview(photoId: "p1", faceId: "f2")
        let p1 = Self.makePhoto(id: "p1")
        let boxes = PhotoLightboxSession.faceBoxes(
            for: p1, canRunFaceAnalysis: true, suggestions: [sug], reviews: [rev]
        )

        var session = PhotoLightboxSession(
            mode: .browse(initialPhotoId: "p1"),
            photoIds: ["p1"],
            initialPhotoId: "p1",
            initialBoxes: boxes
        )
        session.isFocusedOnFace = true

        // Cycle forward and wrap
        session.cycleFace(step: 1, boxes: boxes)
        #expect(session.selectedFaceBoxId == boxes[1].id)
        session.cycleFace(step: 1, boxes: boxes)
        #expect(session.selectedFaceBoxId == boxes[0].id)
        // Cycle backward wraps to end
        session.cycleFace(step: -1, boxes: boxes)
        #expect(session.selectedFaceBoxId == boxes[1].id)

        // First empty tap deselects face & exits focus without hiding chrome
        session.handleEmptyPhotoTap()
        #expect(session.selectedFaceBoxId == nil)
        #expect(session.isFocusedOnFace == false)
        #expect(session.isChromeHidden == false)

        // Second empty tap (no selected face) toggles distraction-free chrome
        session.handleEmptyPhotoTap()
        #expect(session.isChromeHidden == true)
        session.handleEmptyPhotoTap()
        #expect(session.isChromeHidden == false)
    }

    @Test("Removing current photo advances to neighbor and dismisses when last photo removed")
    func photoRemovalAdvancesOrDismisses() {
        var session = PhotoLightboxSession(
            mode: .browse(initialPhotoId: "p2"),
            photoIds: ["p1", "p2", "p3"],
            initialPhotoId: "p2",
            initialBoxes: []
        )

        let kept1 = session.handlePhotoRemoved(removedId: "p2") { _ in [] }
        #expect(kept1 == true)
        #expect(session.currentPhotoId == "p3")
        #expect(session.photoIds == ["p1", "p3"])

        let kept2 = session.handlePhotoRemoved(removedId: "p3") { _ in [] }
        #expect(kept2 == true)
        #expect(session.currentPhotoId == "p1")

        let kept3 = session.handlePhotoRemoved(removedId: "p1") { _ in [] }
        #expect(kept3 == false)
        #expect(session.currentPhotoId == nil)
    }

    @Test("LightboxZoomMath computes aspect-fit, clamps offsets, and centers corner faces")
    func zoomMathClampsAndFocusesSafely() {
        let container = CGSize(width: 400, height: 600)
        let fitted = LightboxZoomMath.aspectFitRect(
            imageSize: CGSize(width: 2000, height: 1000),
            containerSize: container
        )
        #expect(fitted.width == 400)
        #expect(fitted.height == 200)
        #expect(fitted.minX == 0)
        #expect(fitted.minY == 200)

        // Unzoomed offset always clamps to zero
        let unzoomed = LightboxZoomMath.clampedOffset(
            CGSize(width: 120, height: -80),
            scale: 1.0,
            fittedSize: fitted.size,
            containerSize: container
        )
        #expect(unzoomed == .zero)

        // Corner face focus scale stays within [1.8, 3.6] and offset stays clamped
        let cornerFace = Self.makeBox(x: 0.02, y: 0.05, w: 0.08, h: 0.12)
        let (scale, offset) = LightboxZoomMath.focusTransform(
            for: cornerFace,
            fittedRect: fitted,
            containerSize: container
        )
        #expect(scale >= 1.8 && scale <= 3.6)
        let maxX = max(0, (fitted.width * scale - container.width) * 0.5)
        let maxY = max(0, (fitted.height * scale - container.height) * 0.5)
        #expect(abs(offset.width) <= maxX + 0.01)
        #expect(abs(offset.height) <= maxY + 0.01)
    }

    @Test("ActivityPhotoFilter sorts untagged photos to the top in all mode and filters cleanly")
    func activityPhotoFilterSortsUntaggedFirstAndFilters() {
        let miaTag = Self.makeConfirmedTag(photoId: "p1", studentId: "s1", shortName: "Mia")
        let leoTag = Self.makeConfirmedTag(photoId: "p3", studentId: "s2", shortName: "Leo")

        let p1Tagged = Self.makePhoto(id: "p1", tags: [miaTag])
        let p2Untagged = Self.makePhoto(id: "p2")
        let p3Tagged = Self.makePhoto(id: "p3", tags: [leoTag])
        let p4Untagged = Self.makePhoto(id: "p4")
        let photos = [p1Tagged, p2Untagged, p3Tagged, p4Untagged]

        // .all places untagged photos first while preserving relative order within each group
        let allOrdered = ActivityPhotoFilter.all.apply(to: photos)
        #expect(allOrdered.map(\.id) == ["p2", "p4", "p1", "p3"])

        // .untagged returns only untagged photos
        let untaggedOnly = ActivityPhotoFilter.untagged.apply(to: photos)
        #expect(untaggedOnly.map(\.id) == ["p2", "p4"])

        // .student returns only photos tagged with that student
        let miaOnly = ActivityPhotoFilter.student("s1").apply(to: photos)
        #expect(miaOnly.map(\.id) == ["p1"])
    }

    @Test("Review untagged lightbox mode scopes initial queue to untagged photos")
    func reviewUntaggedModeScopesQueueToUntaggedPhotos() {
        let miaTag = Self.makeConfirmedTag(photoId: "p1", studentId: "s1", shortName: "Mia")
        let p1Tagged = Self.makePhoto(id: "p1", tags: [miaTag])
        let p2Untagged = Self.makePhoto(id: "p2")
        let p3Untagged = Self.makePhoto(id: "p3")

        let untaggedIds = PhotoLightboxSession.initialPhotoIds(
            mode: .reviewUntagged,
            displayedPhotos: [p1Tagged, p2Untagged, p3Untagged],
            canAnalyzePhoto: { $0.fileState == .available },
            suggestionsByPhoto: [:],
            reviewQueue: []
        )
        #expect(untaggedIds == ["p2", "p3"])
    }
}
