import CoreGraphics
import CubbyClient
import Foundation
import SwiftUI

// MARK: - Presentation Descriptor

public nonisolated struct PhotoLightboxPresentation: Identifiable, Equatable, Sendable {
    public enum Mode: Equatable, Sendable {
        case browse(initialPhotoId: String)
        case reviewFaces
        case reviewUntagged
    }

    public let id: String
    public let mode: Mode

    public init(mode: Mode) {
        self.mode = mode
        switch mode {
        case .browse(let initialPhotoId):
            self.id = "browse:\(initialPhotoId)"
        case .reviewFaces:
            self.id = "reviewFaces"
        case .reviewUntagged:
            self.id = "reviewUntagged"
        }
    }
}

// MARK: - Pure Zoom & Focus-Face Geometry Math

public nonisolated enum LightboxZoomMath {
    public static let minScale: CGFloat = 1.0
    public static let maxScale: CGFloat = 4.5
    public static let doubleTapScale: CGFloat = 2.4

    public static func aspectFitRect(imageSize: CGSize, containerSize: CGSize) -> CGRect {
        guard imageSize.width > 0, imageSize.height > 0,
              containerSize.width > 0, containerSize.height > 0
        else {
            return CGRect(origin: .zero, size: containerSize)
        }
        let scale = min(containerSize.width / imageSize.width, containerSize.height / imageSize.height)
        let width = imageSize.width * scale
        let height = imageSize.height * scale
        let x = (containerSize.width - width) * 0.5
        let y = (containerSize.height - height) * 0.5
        return CGRect(x: x, y: y, width: width, height: height)
    }

    public static func clampedOffset(
        _ proposed: CGSize,
        scale: CGFloat,
        fittedSize: CGSize,
        containerSize: CGSize
    ) -> CGSize {
        guard scale > 1.001 else { return .zero }
        let scaledW = fittedSize.width * scale
        let scaledH = fittedSize.height * scale
        let maxX = max(0, (scaledW - containerSize.width) * 0.5)
        let maxY = max(0, (scaledH - containerSize.height) * 0.5)
        return CGSize(
            width: min(maxX, max(-maxX, proposed.width)),
            height: min(maxY, max(-maxY, proposed.height))
        )
    }

    /// Computes a smooth zoom scale and clamped translation offset that centers `faceBox`
    /// comfortably in `containerSize`.
    public static func focusTransform(
        for faceBox: MobileNormalizedFaceBox,
        fittedRect: CGRect,
        containerSize: CGSize
    ) -> (scale: CGFloat, offset: CGSize) {
        guard fittedRect.width > 0, fittedRect.height > 0,
              containerSize.width > 0, containerSize.height > 0
        else {
            return (1.0, .zero)
        }
        let boxW = max(12, CGFloat(faceBox.w) * fittedRect.width)
        let boxH = max(12, CGFloat(faceBox.h) * fittedRect.height)
        let targetSide = min(containerSize.width, containerSize.height) * 0.42
        let rawScale = targetSide / max(boxW, boxH)
        let scale = min(3.6, max(1.8, rawScale))

        // Face center relative to the container's center (before scaling)
        let faceCenterX = fittedRect.minX + (CGFloat(faceBox.x) + CGFloat(faceBox.w) * 0.5) * fittedRect.width
        let faceCenterY = fittedRect.minY + (CGFloat(faceBox.y) + CGFloat(faceBox.h) * 0.5) * fittedRect.height
        let dx = (containerSize.width * 0.5) - faceCenterX
        let dy = (containerSize.height * 0.5) - faceCenterY

        let rawOffset = CGSize(width: dx * scale, height: dy * scale)
        let clamped = clampedOffset(
            rawOffset,
            scale: scale,
            fittedSize: fittedRect.size,
            containerSize: containerSize
        )
        return (scale, clamped)
    }
}

// MARK: - Pure Lightbox Navigation & Face-Selection State Machine

public nonisolated struct PhotoLightboxSession: Equatable, Sendable {
    public let mode: PhotoLightboxPresentation.Mode
    public var photoIds: [String]
    public var currentPhotoId: String?
    public var selectedFaceBoxId: String?
    public var isFocusedOnFace: Bool
    public var isChromeHidden: Bool
    public var isReviewComplete: Bool

    public init(
        mode: PhotoLightboxPresentation.Mode,
        photoIds: [String],
        initialPhotoId: String?,
        initialBoxes: [InteractiveFaceBoxItem]
    ) {
        self.mode = mode
        self.photoIds = photoIds
        self.currentPhotoId = initialPhotoId ?? photoIds.first
        self.selectedFaceBoxId = initialBoxes.first(where: \.isPending)?.id
        self.isFocusedOnFace = false
        self.isChromeHidden = false
        self.isReviewComplete = (mode == .reviewFaces && initialBoxes.allSatisfy { !$0.isPending } && photoIds.isEmpty)
    }

    public static func faceBoxes(
        for photo: MobileClassroomPhoto,
        canRunFaceAnalysis: Bool,
        suggestions: [MobileActivityFaceSuggestion],
        reviews: [MobileActivityReviewQueueItem]
    ) -> [InteractiveFaceBoxItem] {
        guard canRunFaceAnalysis else { return [] }
        var items: [InteractiveFaceBoxItem] = []
        // Pending faces first so auto-select and `‹ 1 / N ›` step through unresolved faces first.
        for suggestion in suggestions {
            items.append(.suggestion(suggestion))
        }
        for review in reviews {
            items.append(.review(review))
        }
        for tag in photo.tags {
            if let box = tag.faceBox {
                items.append(.confirmedTag(tag, box))
            }
        }
        return items
    }

    public static func pendingCounts(
        for photo: MobileClassroomPhoto,
        canRunFaceAnalysis: Bool,
        suggestionsByPhoto: [String: [MobileActivityFaceSuggestion]],
        reviewQueue: [MobileActivityReviewQueueItem]
    ) -> (suggestions: Int, reviews: Int) {
        guard canRunFaceAnalysis else { return (0, 0) }
        let sCount = suggestionsByPhoto[photo.id]?.count ?? 0
        let rCount = reviewQueue.filter { $0.photoId == photo.id }.count
        return (sCount, rCount)
    }

    public static func initialPhotoIds(
        mode: PhotoLightboxPresentation.Mode,
        displayedPhotos: [MobileClassroomPhoto],
        canAnalyzePhoto: (MobileClassroomPhoto) -> Bool,
        suggestionsByPhoto: [String: [MobileActivityFaceSuggestion]],
        reviewQueue: [MobileActivityReviewQueueItem]
    ) -> [String] {
        switch mode {
        case .browse:
            return displayedPhotos.map(\.id)
        case .reviewFaces:
            return displayedPhotos.compactMap { photo in
                let counts = pendingCounts(
                    for: photo,
                    canRunFaceAnalysis: canAnalyzePhoto(photo),
                    suggestionsByPhoto: suggestionsByPhoto,
                    reviewQueue: reviewQueue
                )
                return (counts.suggestions + counts.reviews) > 0 ? photo.id : nil
            }
        case .reviewUntagged:
            return displayedPhotos.compactMap { photo in
                photo.tags.isEmpty ? photo.id : nil
            }
        }
    }

    public mutating func selectPhoto(_ photoId: String, boxes: [InteractiveFaceBoxItem]) {
        currentPhotoId = photoId
        selectedFaceBoxId = boxes.first(where: \.isPending)?.id
        isFocusedOnFace = false
        isChromeHidden = false
        if mode == .reviewFaces && boxes.contains(where: \.isPending) {
            isReviewComplete = false
        }
    }

    public mutating func selectFaceBox(_ boxId: String?) {
        if selectedFaceBoxId == boxId {
            selectedFaceBoxId = nil
            isFocusedOnFace = false
        } else {
            selectedFaceBoxId = boxId
            isChromeHidden = false
            if boxId == nil {
                isFocusedOnFace = false
            }
        }
    }

    public mutating func cycleFace(step: Int, boxes: [InteractiveFaceBoxItem]) {
        guard !boxes.isEmpty else {
            selectedFaceBoxId = nil
            isFocusedOnFace = false
            return
        }
        isChromeHidden = false
        if let currentId = selectedFaceBoxId,
           let idx = boxes.firstIndex(where: { $0.id == currentId })
        {
            let nextIdx = (idx + step % boxes.count + boxes.count) % boxes.count
            selectedFaceBoxId = boxes[nextIdx].id
        } else {
            selectedFaceBoxId = step >= 0 ? boxes.first?.id : boxes.last?.id
        }
    }

    public mutating func advanceAfterResolvingFace(
        currentPhotoBoxes: [InteractiveFaceBoxItem],
        nextPendingPhotoId: String?,
        nextPendingPhotoBoxes: [InteractiveFaceBoxItem]
    ) {
        if let nextFaceOnPhoto = currentPhotoBoxes.first(where: \.isPending) {
            selectedFaceBoxId = nextFaceOnPhoto.id
            isChromeHidden = false
            return
        }

        switch mode {
        case .reviewFaces:
            if let nextPhotoId = nextPendingPhotoId {
                if !photoIds.contains(nextPhotoId) {
                    photoIds.append(nextPhotoId)
                }
                currentPhotoId = nextPhotoId
                selectedFaceBoxId = nextPendingPhotoBoxes.first(where: \.isPending)?.id
                isFocusedOnFace = false
                isChromeHidden = false
                isReviewComplete = false
            } else {
                selectedFaceBoxId = nil
                isFocusedOnFace = false
                isChromeHidden = false
                isReviewComplete = true
            }
        case .browse, .reviewUntagged:
            selectedFaceBoxId = nil
            isFocusedOnFace = false
        }
    }

    public mutating func handleEmptyPhotoTap() {
        if selectedFaceBoxId != nil {
            selectedFaceBoxId = nil
            isFocusedOnFace = false
        } else {
            isChromeHidden.toggle()
        }
    }

    /// Updates `photoIds` and `currentPhotoId` after a photo is moved or deleted.
    /// Returns `false` when no photos remain and the Lightbox should dismiss.
    @discardableResult
    public mutating func handlePhotoRemoved(
        removedId: String,
        boxesForPhoto: (String) -> [InteractiveFaceBoxItem]
    ) -> Bool {
        let oldIndex = photoIds.firstIndex(of: removedId) ?? 0
        photoIds.removeAll(where: { $0 == removedId })
        guard !photoIds.isEmpty else {
            currentPhotoId = nil
            selectedFaceBoxId = nil
            isFocusedOnFace = false
            return false
        }
        let nextIndex = min(oldIndex, photoIds.count - 1)
        let nextId = photoIds[nextIndex]
        selectPhoto(nextId, boxes: boxesForPhoto(nextId))
        return true
    }
}
