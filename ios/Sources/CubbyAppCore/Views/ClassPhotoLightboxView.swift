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

// MARK: - Cross-Platform Fullscreen Cover Helper

extension View {
    @ViewBuilder
    func cubbyFullScreenCover<Item: Identifiable, Content: View>(
        item: Binding<Item?>,
        @ViewBuilder content: @escaping (Item) -> Content
    ) -> some View {
        #if os(iOS)
        self.fullScreenCover(item: item, content: content)
        #else
        self.sheet(item: item, content: content)
        #endif
    }
}

// MARK: - Fullscreen Swipeable Photo Lightbox View

struct ClassPhotoLightboxView: View {
    let presentation: PhotoLightboxPresentation
    let detail: PhotoActivityDetailView
    let displayedPhotos: [MobileClassroomPhoto]
    let store: ClassPhotosStore
    let faceAnalysisStore: FaceAnalysisStore?
    let onDetailMutated: () async -> Void
    let onDismiss: () -> Void

    @State private var session: PhotoLightboxSession
    @State private var isCurrentPhotoZoomed = false
    @State private var verticalDismissOffset: CGFloat = 0
    @State private var isTagsSheetPresented = false
    @State private var isMoveSheetPresented = false
    @State private var isConfirmingDelete = false
    @State private var pendingFourthConfirm: FourthPhotoConfirmRequest?
    @State private var sharePayload: ShareBatchPayload?
    @State private var notListedReviewItem: MobileActivityReviewQueueItem?
    @State private var errorMessage: String?
    @State private var statusToast: String?
    @State private var isMutating = false

    private struct FourthPhotoConfirmRequest: Identifiable {
        let id = UUID()
        let photoId: String
        let studentId: String
        let studentName: String
        let currentCount: UInt32
    }

    init(
        presentation: PhotoLightboxPresentation,
        detail: PhotoActivityDetailView,
        displayedPhotos: [MobileClassroomPhoto],
        store: ClassPhotosStore,
        faceAnalysisStore: FaceAnalysisStore?,
        onDetailMutated: @escaping () async -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.presentation = presentation
        self.detail = detail
        self.displayedPhotos = displayedPhotos
        self.store = store
        self.faceAnalysisStore = faceAnalysisStore
        self.onDetailMutated = onDetailMutated
        self.onDismiss = onDismiss

        let suggestionsByPhoto = faceAnalysisStore?.suggestionsByPhoto(for: detail.activity.id) ?? [:]
        let reviewQueue = faceAnalysisStore?.reviewQueue(for: detail.activity.id) ?? []
        let photoIds = PhotoLightboxSession.initialPhotoIds(
            mode: presentation.mode,
            displayedPhotos: displayedPhotos,
            canAnalyzePhoto: { store.actionAvailability(for: $0).canRunFaceAnalysis },
            suggestionsByPhoto: suggestionsByPhoto,
            reviewQueue: reviewQueue
        )

        let initialId: String? = switch presentation.mode {
        case .browse(let id):
            photoIds.contains(id) ? id : photoIds.first
        case .reviewFaces, .reviewUntagged:
            photoIds.first
        }

        let initialBoxes: [InteractiveFaceBoxItem]
        if let initialId,
           let photo = detail.photos.first(where: { $0.id == initialId })
        {
            initialBoxes = PhotoLightboxSession.faceBoxes(
                for: photo,
                canRunFaceAnalysis: store.actionAvailability(for: photo).canRunFaceAnalysis,
                suggestions: suggestionsByPhoto[photo.id] ?? [],
                reviews: reviewQueue.filter { $0.photoId == photo.id }
            )
        } else {
            initialBoxes = []
        }

        _session = State(
            initialValue: PhotoLightboxSession(
                mode: presentation.mode,
                photoIds: photoIds,
                initialPhotoId: initialId,
                initialBoxes: initialBoxes
            )
        )
    }

    private var photosById: [String: MobileClassroomPhoto] {
        Dictionary(uniqueKeysWithValues: detail.photos.map { ($0.id, $0) })
    }

    private var orderedSessionPhotos: [MobileClassroomPhoto] {
        session.photoIds.compactMap { photosById[$0] }
    }

    private var currentPhoto: MobileClassroomPhoto? {
        guard let id = session.currentPhotoId else { return orderedSessionPhotos.first }
        return photosById[id] ?? orderedSessionPhotos.first
    }

    private var currentPhotoIndex: Int? {
        guard let currentPhoto else { return nil }
        return orderedSessionPhotos.firstIndex(where: { $0.id == currentPhoto.id })
    }

    private var suggestionsByPhoto: [String: [MobileActivityFaceSuggestion]] {
        faceAnalysisStore?.suggestionsByPhoto(for: detail.activity.id) ?? [:]
    }

    private var reviewQueue: [MobileActivityReviewQueueItem] {
        faceAnalysisStore?.reviewQueue(for: detail.activity.id) ?? []
    }

    private func faceBoxes(for photo: MobileClassroomPhoto) -> [InteractiveFaceBoxItem] {
        PhotoLightboxSession.faceBoxes(
            for: photo,
            canRunFaceAnalysis: store.actionAvailability(for: photo).canRunFaceAnalysis,
            suggestions: suggestionsByPhoto[photo.id] ?? [],
            reviews: reviewQueue.filter { $0.photoId == photo.id }
        )
    }

    private var currentPhotoBoxes: [InteractiveFaceBoxItem] {
        guard let currentPhoto else { return [] }
        return faceBoxes(for: currentPhoto)
    }

    private var selectedFaceBox: InteractiveFaceBoxItem? {
        guard let selectedId = session.selectedFaceBoxId else { return nil }
        return currentPhotoBoxes.first(where: { $0.id == selectedId })
    }

    private var totalPendingFacesCount: Int {
        displayedPhotos.reduce(0) { acc, photo in
            let counts = PhotoLightboxSession.pendingCounts(
                for: photo,
                canRunFaceAnalysis: store.actionAvailability(for: photo).canRunFaceAnalysis,
                suggestionsByPhoto: suggestionsByPhoto,
                reviewQueue: reviewQueue
            )
            return acc + counts.suggestions + counts.reviews
        }
    }

    private func nextPendingPhoto(excluding photoId: String?) -> MobileClassroomPhoto? {
        // Prefer the next photo after the current index in the session list, then wrap around.
        let candidates = orderedSessionPhotos + displayedPhotos.filter { p in
            !session.photoIds.contains(p.id)
        }
        var seen = Set<String>()
        let uniqueCandidates = candidates.filter { seen.insert($0.id).inserted }
        let startIndex: Int
        if let photoId, let idx = uniqueCandidates.firstIndex(where: { $0.id == photoId }) {
            startIndex = idx + 1
        } else {
            startIndex = 0
        }
        let rotated = Array(uniqueCandidates[startIndex...]) + Array(uniqueCandidates[..<startIndex])
        return rotated.first { photo in
            guard photo.id != photoId else { return false }
            let counts = PhotoLightboxSession.pendingCounts(
                for: photo,
                canRunFaceAnalysis: store.actionAvailability(for: photo).canRunFaceAnalysis,
                suggestionsByPhoto: suggestionsByPhoto,
                reviewQueue: reviewQueue
            )
            return (counts.suggestions + counts.reviews) > 0
        }
    }

    var body: some View {
        GeometryReader { proxy in
            let isLandscape = proxy.size.width > proxy.size.height && proxy.size.height < 520

            ZStack {
                Color.black.ignoresSafeArea()

                Group {
                    if isLandscape {
                        HStack(spacing: 0) {
                            VStack(spacing: 0) {
                                if !session.isChromeHidden {
                                    topChromeBar
                                        .transition(.move(edge: .top).combined(with: .opacity))
                                }
                                photoStageArea
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)

                            if !session.isChromeHidden {
                                Divider()
                                    .overlay(Color.white.opacity(0.14))
                                ScrollView {
                                    taggingTrayContent
                                }
                                .frame(width: min(320, proxy.size.width * 0.40))
                                .background(Color(white: 0.11))
                                .transition(.move(edge: .trailing).combined(with: .opacity))
                            }
                        }
                    } else {
                        VStack(spacing: 0) {
                            if !session.isChromeHidden {
                                topChromeBar
                                    .transition(.move(edge: .top).combined(with: .opacity))
                            }

                            photoStageArea

                            if !session.isChromeHidden {
                                taggingTrayContent
                                    .background(Color(white: 0.11).ignoresSafeArea(edges: .bottom))
                                    .transition(.move(edge: .bottom).combined(with: .opacity))
                            }
                        }
                    }
                }
                .offset(y: verticalDismissOffset)
                .opacity(dismissOpacity)
                .animation(.easeInOut(duration: 0.18), value: session.isChromeHidden)
            }
        }
        #if os(iOS)
        .statusBarHidden(session.isChromeHidden)
        #endif
        .preferredColorScheme(.dark)
        .sheet(isPresented: $isTagsSheetPresented) {
            if let currentPhoto {
                LightboxTagsAndActionsSheet(
                    photo: currentPhoto,
                    detail: detail,
                    store: store,
                    onToggleManualTag: { student, currentlyTagged in
                        await toggleManualTag(photo: currentPhoto, student: student, currentlyTagged: currentlyTagged)
                    },
                    onToggleReportStar: { student, currentlyStarred in
                        await toggleReportStar(photo: currentPhoto, student: student, currentlyStarred: currentlyStarred)
                    },
                    onSetAsCover: {
                        await setAsCover(photo: currentPhoto)
                    },
                    onTapMove: {
                        isTagsSheetPresented = false
                        isMoveSheetPresented = true
                    },
                    onTapShare: {
                        guard let path = currentPhoto.localFilePath else { return }
                        isTagsSheetPresented = false
                        sharePayload = ShareBatchPayload(urls: [URL(fileURLWithPath: path)])
                    },
                    onTapDelete: {
                        isTagsSheetPresented = false
                        isConfirmingDelete = true
                    }
                )
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
            }
        }
        .sheet(item: $notListedReviewItem) { item in
            let taggedIds = Set(photosById[item.photoId]?.tags.map(\.studentId) ?? [])
            NotListedStudentPickerSheet(
                item: item,
                roster: detail.roster,
                alreadyTaggedStudentIds: taggedIds,
                onResolve: { pickedStudentId in
                    Task { await resolveNotListed(item, pickedStudentId: pickedStudentId) }
                }
            )
        }
        .sheet(isPresented: $isMoveSheetPresented) {
            if let currentPhoto {
                MovePhotoPickerSheet(
                    photo: currentPhoto,
                    activities: detail.availableActivities,
                    currentActivityId: detail.activity.id,
                    onSelectDestination: { destId in
                        Task { await movePhoto(currentPhoto, to: destId) }
                    }
                )
            }
        }
        .confirmationDialog(
            "Delete this photo?",
            isPresented: $isConfirmingDelete,
            titleVisibility: .visible
        ) {
            if let currentPhoto {
                Button("Delete Photo", role: .destructive) {
                    Task { await deletePhoto(currentPhoto) }
                }
            }
        }
        .alert(
            "Add 4th Photo?",
            isPresented: Binding(
                get: { pendingFourthConfirm != nil },
                set: { if !$0 { pendingFourthConfirm = nil } }
            ),
            presenting: pendingFourthConfirm
        ) { req in
            Button("Add Photo") {
                Task {
                    await confirmFourthReportPhoto(photoId: req.photoId, studentId: req.studentId)
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: { req in
            Text(
                "\(req.studentName) already has \(req.currentCount) photos selected in \(detail.activity.name). Add a 4th photo?"
            )
        }
        .cubbyNativePhotoShareSheet(payload: $sharePayload)
        .accessibilityIdentifier("cubby.photos.lightbox")
    }

    private var dismissOpacity: Double {
        let progress = min(1.0, abs(verticalDismissOffset) / 260.0)
        return max(0.35, 1.0 - progress * 0.55)
    }

    // MARK: - Top Chrome Bar

    private var topChromeBar: some View {
        HStack(spacing: 10) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                onDismiss()
            } label: {
                Text("Done")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 14)
                    .frame(minHeight: 38)
                    .background(Capsule().fill(Color.white.opacity(0.14)))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("cubby.photos.lightboxDoneButton")

            Spacer(minLength: 4)

            if let idx = currentPhotoIndex {
                VStack(spacing: 1) {
                    Text("\(idx + 1) / \(orderedSessionPhotos.count)")
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(.white)
                    if session.mode == .reviewFaces && totalPendingFacesCount > 0 {
                        Text("\(totalPendingFacesCount) face\(totalPendingFacesCount == 1 ? "" : "s") left")
                            .font(.caption2.weight(.medium))
                            .monospacedDigit()
                            .foregroundStyle(.white.opacity(0.7))
                    } else if session.mode == .reviewUntagged {
                        let remainingUntagged = orderedSessionPhotos.filter { $0.tags.isEmpty }.count
                        Text(
                            remainingUntagged > 0
                                ? "\(remainingUntagged) untagged left"
                                : "All tagged"
                        )
                        .font(.caption2.weight(.medium))
                        .monospacedDigit()
                        .foregroundStyle(remainingUntagged > 0 ? Color.white.opacity(0.7) : CubbyTheme.emerald)
                    }
                }
            }

            Spacer(minLength: 4)

            if selectedFaceBox != nil {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    withAnimation(.spring(response: 0.28, dampingFraction: 0.86)) {
                        session.isFocusedOnFace.toggle()
                    }
                } label: {
                    Label(
                        session.isFocusedOnFace ? "Fit" : "Focus",
                        systemImage: session.isFocusedOnFace
                            ? "arrow.down.right.and.arrow.up.left"
                            : "viewfinder"
                    )
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 38)
                    .background(
                        Capsule().fill(
                            session.isFocusedOnFace
                                ? CubbyTheme.emerald
                                : Color.white.opacity(0.14)
                        )
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.photos.lightboxFocusToggle")
            }

            if currentPhoto != nil {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    isTagsSheetPresented = true
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .font(.title3)
                        .foregroundStyle(.white)
                        .frame(width: 38, height: 38)
                        .background(Circle().fill(Color.white.opacity(0.14)))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Tags and actions")
                .accessibilityIdentifier("cubby.photos.lightboxMoreButton")
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Color.black.opacity(0.88))
    }

    // MARK: - Swipeable Photo Stage

    private var photoStageArea: some View {
        ZStack(alignment: .top) {
            if orderedSessionPhotos.isEmpty {
                VStack(spacing: 12) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 46))
                        .foregroundStyle(CubbyTheme.emerald)
                    Text("No Photos to Review")
                        .font(.headline)
                        .foregroundStyle(.white)
                    Button("Done") { onDismiss() }
                        .buttonStyle(.borderedProminent)
                        .tint(CubbyTheme.emerald)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                let selectionBinding = Binding<String>(
                    get: { session.currentPhotoId ?? orderedSessionPhotos[0].id },
                    set: { newId in
                        guard newId != session.currentPhotoId else { return }
                        isCurrentPhotoZoomed = false
                        let nextBoxes = photosById[newId].map(faceBoxes(for:)) ?? []
                        session.selectPhoto(newId, boxes: nextBoxes)
                    }
                )

                #if os(iOS)
                TabView(selection: selectionBinding) {
                    ForEach(orderedSessionPhotos) { photo in
                        photoPageView(photo)
                            .tag(photo.id)
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: .never))
                .scrollDisabled(isCurrentPhotoZoomed)
                #else
                if let currentPhoto {
                    ZStack {
                        photoPageView(currentPhoto)
                        HStack {
                            if let idx = currentPhotoIndex, idx > 0 {
                                Button {
                                    selectionBinding.wrappedValue = orderedSessionPhotos[idx - 1].id
                                } label: {
                                    Image(systemName: "chevron.left")
                                        .font(.title3.weight(.bold))
                                        .foregroundStyle(.white)
                                        .frame(width: 40, height: 40)
                                        .background(Circle().fill(Color.black.opacity(0.55)))
                                }
                                .buttonStyle(.plain)
                            }
                            Spacer()
                            if let idx = currentPhotoIndex, idx < orderedSessionPhotos.count - 1 {
                                Button {
                                    selectionBinding.wrappedValue = orderedSessionPhotos[idx + 1].id
                                } label: {
                                    Image(systemName: "chevron.right")
                                        .font(.title3.weight(.bold))
                                        .foregroundStyle(.white)
                                        .frame(width: 40, height: 40)
                                        .background(Circle().fill(Color.black.opacity(0.55)))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(.horizontal, 12)
                    }
                }
                #endif
            }

            // Floating status / error toast
            VStack(spacing: 6) {
                if let statusToast {
                    Text(statusToast)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(CubbyTheme.emerald.opacity(0.92)))
                        .transition(.opacity)
                }
                if let errorMessage {
                    Text(errorMessage)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(Color.red.opacity(0.88)))
                }
            }
            .padding(.top, 10)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .simultaneousGesture(verticalDismissGesture)
    }

    private var verticalDismissGesture: some Gesture {
        DragGesture(minimumDistance: 16, coordinateSpace: .local)
            .onChanged { value in
                guard !isCurrentPhotoZoomed else { return }
                let dy = value.translation.height
                let dx = abs(value.translation.width)
                guard dy > 0, dy > dx * 1.35 else { return }
                verticalDismissOffset = dy
            }
            .onEnded { value in
                guard !isCurrentPhotoZoomed else {
                    verticalDismissOffset = 0
                    return
                }
                let dy = value.translation.height
                let dx = abs(value.translation.width)
                if dy > 95, dy > dx * 1.3 {
                    onDismiss()
                } else {
                    withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                        verticalDismissOffset = 0
                    }
                }
            }
    }

    @ViewBuilder
    private func photoPageView(_ photo: MobileClassroomPhoto) -> some View {
        let availability = store.actionAvailability(for: photo)
        let isActivePage = (photo.id == session.currentPhotoId)
        let boxes = faceBoxes(for: photo)

        if availability.fileState == .available {
            LightboxZoomablePhotoStage(
                localFilePath: photo.localFilePath,
                faceBoxes: session.isChromeHidden ? [] : boxes,
                selectedBoxId: isActivePage ? session.selectedFaceBoxId : nil,
                isFocusedOnFace: isActivePage ? session.isFocusedOnFace : false,
                onSelectBox: { boxId in
                    CubbyTheme.triggerSelectionHaptic()
                    session.selectFaceBox(boxId)
                },
                onTapEmptySpace: {
                    session.handleEmptyPhotoTap()
                },
                onZoomStateChanged: { zoomed in
                    if isActivePage {
                        isCurrentPhotoZoomed = zoomed
                        if !zoomed && session.isFocusedOnFace {
                            session.isFocusedOnFace = false
                        }
                    }
                }
            )
        } else {
            ClassroomPhotoUnavailablePlaceholderView(photo: photo, style: .detail)
                .padding(24)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
                .onTapGesture {
                    session.handleEmptyPhotoTap()
                }
        }
    }

    // MARK: - Bottom / Side Thumb-Friendly Tagging Tray

    private var taggingTrayContent: some View {
        VStack(alignment: .leading, spacing: 12) {
            if session.isReviewComplete {
                reviewCompleteTrayCard
            } else if let currentPhoto {
                if currentPhotoBoxes.count > 1 {
                    faceCycleHeader(boxes: currentPhotoBoxes)
                }

                if let selectedFaceBox {
                    selectedFaceTrayCard(selectedFaceBox, photo: currentPhoto)
                } else {
                    restingSummaryTrayCard(photo: currentPhoto)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func faceCycleHeader(boxes: [InteractiveFaceBoxItem]) -> some View {
        let currentIdx = boxes.firstIndex(where: { $0.id == session.selectedFaceBoxId })
        let label = currentIdx.map { "Face \($0 + 1) of \(boxes.count)" } ?? "\(boxes.count) faces detected"

        return HStack(spacing: 8) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                session.cycleFace(step: -1, boxes: boxes)
            } label: {
                Image(systemName: "chevron.left")
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(.white)
                    .frame(width: 44, height: 36)
                    .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.white.opacity(0.12)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Previous face")
            .accessibilityIdentifier("cubby.photos.lightboxPrevFaceButton")

            Spacer()

            Text(label)
                .font(.caption.weight(.semibold))
                .monospacedDigit()
                .foregroundStyle(.white.opacity(0.85))

            Spacer()

            Button {
                CubbyTheme.triggerSelectionHaptic()
                session.cycleFace(step: 1, boxes: boxes)
            } label: {
                Image(systemName: "chevron.right")
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(.white)
                    .frame(width: 44, height: 36)
                    .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.white.opacity(0.12)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Next face")
            .accessibilityIdentifier("cubby.photos.lightboxNextFaceButton")
        }
    }

    private var reviewCompleteTrayCard: some View {
        VStack(spacing: 12) {
            HStack(spacing: 12) {
                Image(systemName: "checkmark.circle.fill")
                    .font(.title)
                    .foregroundStyle(CubbyTheme.emerald)
                VStack(alignment: .leading, spacing: 2) {
                    Text("All faces reviewed")
                        .font(.headline)
                        .foregroundStyle(.white)
                    Text("Every detected face in this Activity has been handled.")
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.7))
                }
                Spacer()
            }

            Button {
                CubbyTheme.triggerSuccessHaptic()
                onDismiss()
            } label: {
                Text("Done")
                    .font(.subheadline.weight(.bold))
                    .frame(maxWidth: .infinity, minHeight: 46)
            }
            .buttonStyle(.borderedProminent)
            .tint(CubbyTheme.emerald)
            .accessibilityIdentifier("cubby.photos.lightboxReviewCompleteDoneButton")
        }
    }

    @ViewBuilder
    private func selectedFaceTrayCard(
        _ item: InteractiveFaceBoxItem,
        photo: MobileClassroomPhoto
    ) -> some View {
        switch item {
        case .suggestion(let suggestion):
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 12) {
                    FaceCropThumbnailView(
                        localFilePath: photo.localFilePath,
                        faceBox: suggestion.faceBox,
                        size: 58,
                        cornerRadius: 12,
                        maxPixelSize: 1200
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(CubbyTheme.emerald.opacity(0.65), lineWidth: 1.5)
                    )

                    VStack(alignment: .leading, spacing: 2) {
                        Text("Suggested match")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(CubbyTheme.emerald)
                        Text(suggestion.studentFullName)
                            .font(.headline)
                            .foregroundStyle(.white)
                            .lineLimit(1)
                    }

                    Spacer()

                    if totalPendingFacesCount > 0 {
                        Text("\(totalPendingFacesCount) left")
                            .font(.caption.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(.white.opacity(0.65))
                    }
                }

                HStack(spacing: 8) {
                    Button {
                        Task { await acceptSuggestion(suggestion) }
                    } label: {
                        Text("Tag \(suggestion.studentShortName) ✓")
                            .font(.subheadline.weight(.bold))
                            .lineLimit(1)
                            .frame(maxWidth: .infinity, minHeight: 46)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.emerald)
                    .disabled(isMutating)
                    .accessibilityIdentifier("cubby.photos.lightboxAcceptSuggestion")

                    Button {
                        Task { await rejectSuggestion(suggestion) }
                    } label: {
                        Text("Not \(suggestion.studentShortName)")
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            .padding(.horizontal, 6)
                            .frame(minHeight: 46)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(isMutating)
                    .accessibilityIdentifier("cubby.photos.lightboxRejectSuggestion")

                    Button(role: .destructive) {
                        Task { await dismissFaceBox(photoId: photo.id, faceBox: suggestion.faceBox) }
                    } label: {
                        Image(systemName: "xmark")
                            .font(.subheadline.weight(.bold))
                            .frame(width: 46, height: 46)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(isMutating)
                    .accessibilityLabel("Dismiss face")
                    .accessibilityIdentifier("cubby.photos.lightboxDismissFace")
                }
            }

        case .review(let reviewItem):
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 12) {
                    FaceCropThumbnailView(
                        localFilePath: photo.localFilePath,
                        faceBox: reviewItem.faceBox,
                        size: 58,
                        cornerRadius: 12,
                        maxPixelSize: 1200
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(Color.orange.opacity(0.75), lineWidth: 1.5)
                    )

                    VStack(alignment: .leading, spacing: 2) {
                        Text("Who is this?")
                            .font(.headline)
                            .foregroundStyle(.white)
                        Text("Tap the matching student")
                            .font(.caption)
                            .foregroundStyle(.white.opacity(0.68))
                    }

                    Spacer()

                    if totalPendingFacesCount > 0 {
                        Text("\(totalPendingFacesCount) left")
                            .font(.caption.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(.white.opacity(0.65))
                    }
                }

                if !reviewItem.candidates.isEmpty {
                    HStack(spacing: 8) {
                        ForEach(reviewItem.candidates.prefix(3), id: \.studentId) { candidate in
                            Button {
                                Task {
                                    await acceptReviewCandidate(reviewItem, studentId: candidate.studentId)
                                }
                            } label: {
                                Text(candidate.studentShortName)
                                    .font(.subheadline.weight(.bold))
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity, minHeight: 46)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(CubbyTheme.emerald)
                            .disabled(isMutating)
                            .accessibilityIdentifier("cubby.photos.reviewCandidate.\(candidate.studentId)")
                        }
                    }
                }

                HStack(spacing: 8) {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        notListedReviewItem = reviewItem
                    } label: {
                        Text("Not listed…")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(isMutating)
                    .accessibilityIdentifier("cubby.photos.reviewNotListedButton")

                    Button(role: .destructive) {
                        Task { await dismissFaceBox(photoId: photo.id, faceBox: reviewItem.faceBox) }
                    } label: {
                        Text("Dismiss")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(isMutating)
                    .accessibilityIdentifier("cubby.photos.reviewDismissButton")
                }
            }

        case .confirmedTag(let tag, let box):
            let isStarred = photo.reportSelectedStudentIds.contains(tag.studentId)
            let rosterStudent = detail.roster.first(where: { $0.studentId == tag.studentId })

            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 12) {
                    FaceCropThumbnailView(
                        localFilePath: photo.localFilePath,
                        faceBox: box,
                        size: 54,
                        cornerRadius: 12,
                        maxPixelSize: 1200
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(CubbyTheme.emerald, lineWidth: 1.5)
                    )

                    VStack(alignment: .leading, spacing: 2) {
                        Text(tag.studentFullName)
                            .font(.headline)
                            .foregroundStyle(.white)
                            .lineLimit(1)
                        Text(Self.tagSourceLabel(tag.source))
                            .font(.caption)
                            .foregroundStyle(.white.opacity(0.68))
                    }

                    Spacer()
                }

                HStack(spacing: 8) {
                    if detail.activity.category != nil, let student = rosterStudent {
                        Button {
                            Task {
                                await toggleReportStar(
                                    photo: photo,
                                    student: student,
                                    currentlyStarred: isStarred
                                )
                            }
                        } label: {
                            Label(
                                isStarred ? "In Report" : "★ Report",
                                systemImage: isStarred ? "star.fill" : "star"
                            )
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(isStarred ? .orange : CubbyTheme.emerald)
                        .disabled(isMutating)
                        .accessibilityIdentifier("cubby.photos.lightboxReportStar.\(student.studentId)")
                    }

                    Button(role: .destructive) {
                        if let student = rosterStudent {
                            Task {
                                await toggleManualTag(photo: photo, student: student, currentlyTagged: true)
                                session.selectFaceBox(nil)
                            }
                        }
                    } label: {
                        Text("Remove Tag")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(.red)
                    .disabled(isMutating || rosterStudent == nil)
                    .accessibilityIdentifier("cubby.photos.lightboxRemoveTag")
                }
            }
        }
    }

    private func restingSummaryTrayCard(photo: MobileClassroomPhoto) -> some View {
        let tagNames = photo.tags.map(\.studentShortName)
        let nextPending = nextPendingPhoto(excluding: photo.id)

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                if tagNames.isEmpty {
                    Text(currentPhotoBoxes.isEmpty ? "No faces detected on this photo" : "Tap a face box to tag")
                        .font(.subheadline)
                        .foregroundStyle(.white.opacity(0.75))
                        .lineLimit(1)
                } else {
                    Text("Tagged: \(tagNames.joined(separator: ", "))")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.white)
                        .lineLimit(2)
                }

                Spacer(minLength: 4)

                if let nextPending {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        isCurrentPhotoZoomed = false
                        if !session.photoIds.contains(nextPending.id) {
                            session.photoIds.append(nextPending.id)
                        }
                        session.selectPhoto(nextPending.id, boxes: faceBoxes(for: nextPending))
                    } label: {
                        HStack(spacing: 4) {
                            Text("Next pending")
                            Image(systemName: "arrow.right")
                        }
                        .font(.caption.weight(.bold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 36)
                        .background(Capsule().fill(CubbyTheme.emerald))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("cubby.photos.lightboxNextPendingButton")
                }
            }

            Button {
                CubbyTheme.triggerSelectionHaptic()
                isTagsSheetPresented = true
            } label: {
                Label("Manual Tags & Actions", systemImage: "tag")
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.bordered)
            .tint(.white)
            .accessibilityIdentifier("cubby.photos.lightboxManualTagsButton")
        }
    }

    // MARK: - Actions & Auto-Advance

    private func showToast(_ text: String) {
        statusToast = text
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            if statusToast == text {
                statusToast = nil
            }
        }
    }

    private func advanceAfterMutation(on photoId: String) {
        let updatedPhoto = photosById[photoId]
        let updatedBoxes = updatedPhoto.map(faceBoxes(for:)) ?? []
        let nextPhoto = nextPendingPhoto(excluding: photoId)
        let nextBoxes = nextPhoto.map(faceBoxes(for:)) ?? []
        if nextPhoto?.id != photoId {
            isCurrentPhotoZoomed = false
        }
        withAnimation(.easeInOut(duration: 0.2)) {
            session.advanceAfterResolvingFace(
                currentPhotoBoxes: updatedBoxes,
                nextPendingPhotoId: nextPhoto?.id,
                nextPendingPhotoBoxes: nextBoxes
            )
        }
    }

    private func acceptSuggestion(_ suggestion: MobileActivityFaceSuggestion) async {
        guard let faceAnalysisStore else { return }
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            _ = try await faceAnalysisStore.acceptSuggestion(
                suggestion,
                activityId: detail.activity.id
            )
            CubbyTheme.triggerSuccessHaptic()
            await onDetailMutated()
            advanceAfterMutation(on: suggestion.photoId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func rejectSuggestion(_ suggestion: MobileActivityFaceSuggestion) async {
        guard let faceAnalysisStore else { return }
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            try await faceAnalysisStore.rejectSuggestion(
                suggestion,
                activityId: detail.activity.id
            )
            CubbyTheme.triggerSelectionHaptic()
            await onDetailMutated()
            advanceAfterMutation(on: suggestion.photoId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func acceptReviewCandidate(
        _ item: MobileActivityReviewQueueItem,
        studentId: String
    ) async {
        guard let faceAnalysisStore else { return }
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            _ = try await faceAnalysisStore.acceptReviewCandidate(
                item,
                studentId: studentId,
                activityId: detail.activity.id
            )
            CubbyTheme.triggerSuccessHaptic()
            await onDetailMutated()
            advanceAfterMutation(on: item.photoId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func resolveNotListed(
        _ item: MobileActivityReviewQueueItem,
        pickedStudentId: String?
    ) async {
        guard let faceAnalysisStore else { return }
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            try await faceAnalysisStore.resolveReviewNotListed(
                item,
                pickedStudentId: pickedStudentId,
                activityId: detail.activity.id
            )
            CubbyTheme.triggerSuccessHaptic()
            await onDetailMutated()
            advanceAfterMutation(on: item.photoId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func dismissFaceBox(photoId: String, faceBox: MobileNormalizedFaceBox) async {
        guard let faceAnalysisStore else { return }
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            try await faceAnalysisStore.dismissReviewItem(
                MobileActivityReviewQueueItem(
                    photoId: photoId,
                    faceId: "",
                    faceBox: faceBox,
                    candidates: []
                ),
                activityId: detail.activity.id
            )
            CubbyTheme.triggerSelectionHaptic()
            await onDetailMutated()
            advanceAfterMutation(on: photoId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func toggleManualTag(
        photo: MobileClassroomPhoto,
        student: MobileActivityRosterStudent,
        currentlyTagged: Bool
    ) async {
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            _ = try await store.setPhotoTag(
                photoId: photo.id,
                studentId: student.studentId,
                tagged: !currentlyTagged
            )
            CubbyTheme.triggerSelectionHaptic()
            await onDetailMutated()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func toggleReportStar(
        photo: MobileClassroomPhoto,
        student: MobileActivityRosterStudent,
        currentlyStarred: Bool
    ) async {
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            if currentlyStarred {
                _ = try await store.deselectPhotoForReport(
                    studentId: student.studentId,
                    photoId: photo.id
                )
                CubbyTheme.triggerSelectionHaptic()
                await onDetailMutated()
            } else {
                let outcome = try await store.selectPhotoForReport(
                    studentId: student.studentId,
                    photoId: photo.id,
                    confirmFourthPhoto: false
                )
                switch outcome {
                case .selected, .alreadySelected:
                    CubbyTheme.triggerSuccessHaptic()
                    await onDetailMutated()
                case .needsFourthPhotoConfirmation(_, let currentCount):
                    pendingFourthConfirm = FourthPhotoConfirmRequest(
                        photoId: photo.id,
                        studentId: student.studentId,
                        studentName: student.shortName,
                        currentCount: currentCount
                    )
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func confirmFourthReportPhoto(photoId: String, studentId: String) async {
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            _ = try await store.selectPhotoForReport(
                studentId: studentId,
                photoId: photoId,
                confirmFourthPhoto: true
            )
            CubbyTheme.triggerSuccessHaptic()
            await onDetailMutated()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func setAsCover(photo: MobileClassroomPhoto) async {
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            _ = try await store.setActivityCover(activityId: detail.activity.id, fromPhotoId: photo.id)
            CubbyTheme.triggerSuccessHaptic()
            showToast("Set as Activity cover")
            await onDetailMutated()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func movePhoto(_ photo: MobileClassroomPhoto, to destinationActivityId: String?) async {
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            let result = try await store.movePhotos(photoIds: [photo.id], toActivityId: destinationActivityId)
            if result.movedCount == 0 && result.skippedDuplicateCount > 0 {
                showToast("Photo is already in that Activity")
                return
            }
            CubbyTheme.triggerSuccessHaptic()
            await onDetailMutated()
            let hasRemaining = session.handlePhotoRemoved(removedId: photo.id) { id in
                photosById[id].map(faceBoxes(for:)) ?? []
            }
            if !hasRemaining {
                onDismiss()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func deletePhoto(_ photo: MobileClassroomPhoto) async {
        isMutating = true
        errorMessage = nil
        defer { isMutating = false }
        do {
            _ = try await store.deletePhotos(photoIds: [photo.id])
            CubbyTheme.triggerSuccessHaptic()
            await onDetailMutated()
            let hasRemaining = session.handlePhotoRemoved(removedId: photo.id) { id in
                photosById[id].map(faceBoxes(for:)) ?? []
            }
            if !hasRemaining {
                onDismiss()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private static func tagSourceLabel(_ source: MobilePhotoTagSource) -> String {
        switch source {
        case .manual: return "Tagged manually"
        case .faceChip: return "Tagged from face chip"
        case .reviewQueue: return "Tagged from review queue"
        case .backfill: return "Tagged via face backfill"
        case .wasAFaceTag: return "Was a face tag"
        }
    }
}

// MARK: - Zoomable Photo Stage with Pixel-Locked Enlarged-Target Face Boxes

private struct LightboxZoomablePhotoStage: View {
    let localFilePath: String?
    let faceBoxes: [InteractiveFaceBoxItem]
    let selectedBoxId: String?
    let isFocusedOnFace: Bool
    let onSelectBox: (String) -> Void
    let onTapEmptySpace: () -> Void
    let onZoomStateChanged: (Bool) -> Void

    @Environment(\.displayScale) private var displayScale
    @State private var loadedImage: CGImage?
    @State private var scale: CGFloat = 1.0
    @State private var lastScale: CGFloat = 1.0
    @State private var offset: CGSize = .zero
    @State private var lastOffset: CGSize = .zero
    @State private var containerSize: CGSize = .zero

    private var selectedFaceBox: InteractiveFaceBoxItem? {
        guard let selectedBoxId else { return nil }
        return faceBoxes.first(where: { $0.id == selectedBoxId })
    }

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size

            ZStack {
                Color.black
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        toggleDoubleTapZoom(containerSize: size)
                    }
                    .onTapGesture(count: 1) {
                        onTapEmptySpace()
                    }

                if let loadedImage {
                    let imageRect = LightboxZoomMath.aspectFitRect(
                        imageSize: CGSize(width: loadedImage.width, height: loadedImage.height),
                        containerSize: size
                    )

                    ZStack {
                        Image(decorative: loadedImage, scale: max(1, displayScale))
                            .resizable()
                            .aspectRatio(contentMode: .fit)
                            .frame(width: imageRect.width, height: imageRect.height)
                            .position(x: imageRect.midX, y: imageRect.midY)
                            .contentShape(Rectangle())
                            .onTapGesture(count: 2) {
                                toggleDoubleTapZoom(containerSize: size)
                            }
                            .onTapGesture(count: 1) {
                                onTapEmptySpace()
                            }

                        ForEach(faceBoxes) { item in
                            faceBoxOverlay(item: item, imageRect: imageRect)
                        }
                    }
                    .frame(width: size.width, height: size.height)
                    .scaleEffect(scale)
                    .offset(offset)
                    .gesture(magnifyGesture(imageRect: imageRect, containerSize: size))
                    .gesture(panGesture(imageRect: imageRect, containerSize: size), isEnabled: scale > 1.01)
                } else {
                    ProgressView()
                        .tint(.white.opacity(0.7))
                }
            }
            .clipped()
            .onAppear {
                containerSize = size
                applyFocusStateIfNeeded(containerSize: size)
            }
            .onChange(of: size) { _, newSize in
                containerSize = newSize
                applyFocusStateIfNeeded(containerSize: newSize)
            }
            .onChange(of: isFocusedOnFace) { _, _ in
                applyFocusStateIfNeeded(containerSize: size)
            }
            .onChange(of: selectedBoxId) { _, _ in
                if isFocusedOnFace {
                    applyFocusStateIfNeeded(containerSize: size)
                }
            }
        }
        .task(id: localFilePath) {
            scale = 1.0
            lastScale = 1.0
            offset = .zero
            lastOffset = .zero
            onZoomStateChanged(false)

            guard let path = localFilePath, !path.isEmpty else {
                loadedImage = nil
                return
            }
            let decoded = await ClassroomPhotoImageCache.shared.image(
                forPath: path,
                maxPixelSize: 2048
            )
            guard !Task.isCancelled else { return }
            loadedImage = decoded
            if isFocusedOnFace {
                applyFocusStateIfNeeded(containerSize: containerSize)
            }
        }
    }

    @ViewBuilder
    private func faceBoxOverlay(item: InteractiveFaceBoxItem, imageRect: CGRect) -> some View {
        let isSelected = (selectedBoxId == item.id)
        let visualWidth = max(24, CGFloat(item.faceBox.w) * imageRect.width)
        let visualHeight = max(24, CGFloat(item.faceBox.h) * imageRect.height)
        let centerX = imageRect.minX + (CGFloat(item.faceBox.x) + CGFloat(item.faceBox.w) * 0.5) * imageRect.width
        let centerY = imageRect.minY + (CGFloat(item.faceBox.y) + CGFloat(item.faceBox.h) * 0.5) * imageRect.height

        // Keep label legible even when zoomed in without blowing up to giant text.
        let inverseScale = 1.0 / max(1.0, min(scale, 2.5))

        Button {
            onSelectBox(item.id)
        } label: {
            ZStack {
                ZStack(alignment: .bottomLeading) {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .stroke(
                            item.accentColor,
                            style: StrokeStyle(
                                lineWidth: (isSelected ? 3.0 : 2.0) * inverseScale,
                                dash: item.isDashed ? [6 * inverseScale, 3 * inverseScale] : []
                            )
                        )
                        .background(
                            RoundedRectangle(cornerRadius: 7, style: .continuous)
                                .fill(item.accentColor.opacity(isSelected ? 0.20 : 0.05))
                        )
                        .overlay {
                            if isSelected {
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .stroke(.white.opacity(0.9), lineWidth: 1.2 * inverseScale)
                                    .padding(-2 * inverseScale)
                            }
                        }

                    Text(item.badgeText)
                        .font(.caption2.weight(.bold))
                        .lineLimit(1)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(item.accentColor))
                        .foregroundStyle(.white)
                        .shadow(color: .black.opacity(0.45), radius: 2, y: 1)
                        .scaleEffect(inverseScale, anchor: .topLeading)
                        .offset(y: 16 * inverseScale)
                }
                .frame(width: visualWidth, height: visualHeight)
            }
            // Enforce ≥44×44pt touch target regardless of how small the face box is visually.
            .frame(minWidth: max(44, visualWidth), minHeight: max(44, visualHeight))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .position(x: centerX, y: centerY)
        .accessibilityIdentifier("cubby.photos.detailFaceBox.\(item.id)")
    }

    private func magnifyGesture(imageRect: CGRect, containerSize: CGSize) -> some Gesture {
        MagnifyGesture()
            .onChanged { value in
                let proposed = lastScale * value.magnification
                scale = min(LightboxZoomMath.maxScale, max(LightboxZoomMath.minScale, proposed))
                offset = LightboxZoomMath.clampedOffset(
                    offset,
                    scale: scale,
                    fittedSize: imageRect.size,
                    containerSize: containerSize
                )
                onZoomStateChanged(scale > 1.01)
            }
            .onEnded { _ in
                if scale < 1.06 {
                    withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                        scale = 1.0
                        lastScale = 1.0
                        offset = .zero
                        lastOffset = .zero
                    }
                    onZoomStateChanged(false)
                } else {
                    lastScale = scale
                    offset = LightboxZoomMath.clampedOffset(
                        offset,
                        scale: scale,
                        fittedSize: imageRect.size,
                        containerSize: containerSize
                    )
                    lastOffset = offset
                    onZoomStateChanged(true)
                }
            }
    }

    private func panGesture(imageRect: CGRect, containerSize: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 4)
            .onChanged { value in
                let proposed = CGSize(
                    width: lastOffset.width + value.translation.width,
                    height: lastOffset.height + value.translation.height
                )
                offset = LightboxZoomMath.clampedOffset(
                    proposed,
                    scale: scale,
                    fittedSize: imageRect.size,
                    containerSize: containerSize
                )
            }
            .onEnded { _ in
                lastOffset = offset
            }
    }

    private func toggleDoubleTapZoom(containerSize: CGSize) {
        withAnimation(.spring(response: 0.28, dampingFraction: 0.85)) {
            if scale > 1.05 {
                scale = 1.0
                lastScale = 1.0
                offset = .zero
                lastOffset = .zero
                onZoomStateChanged(false)
            } else {
                scale = LightboxZoomMath.doubleTapScale
                lastScale = scale
                offset = .zero
                lastOffset = .zero
                onZoomStateChanged(true)
            }
        }
    }

    private func applyFocusStateIfNeeded(containerSize: CGSize) {
        guard containerSize.width > 0, containerSize.height > 0 else { return }
        if isFocusedOnFace, let loadedImage, let selectedFaceBox {
            let fitted = LightboxZoomMath.aspectFitRect(
                imageSize: CGSize(width: loadedImage.width, height: loadedImage.height),
                containerSize: containerSize
            )
            let transform = LightboxZoomMath.focusTransform(
                for: selectedFaceBox.faceBox,
                fittedRect: fitted,
                containerSize: containerSize
            )
            withAnimation(.spring(response: 0.30, dampingFraction: 0.86)) {
                scale = transform.scale
                lastScale = transform.scale
                offset = transform.offset
                lastOffset = transform.offset
            }
            onZoomStateChanged(true)
        } else if !isFocusedOnFace && scale > 1.01 {
            withAnimation(.spring(response: 0.28, dampingFraction: 0.86)) {
                scale = 1.0
                lastScale = 1.0
                offset = .zero
                lastOffset = .zero
            }
            onZoomStateChanged(false)
        }
    }
}

// MARK: - Slide-Up Tags & Actions Inspector Sheet

private struct LightboxTagsAndActionsSheet: View {
    let photo: MobileClassroomPhoto
    let detail: PhotoActivityDetailView
    let store: ClassPhotosStore
    let onToggleManualTag: (MobileActivityRosterStudent, Bool) async -> Void
    let onToggleReportStar: (MobileActivityRosterStudent, Bool) async -> Void
    let onSetAsCover: () async -> Void
    let onTapMove: () -> Void
    let onTapShare: () -> Void
    let onTapDelete: () -> Void

    @Environment(\.dismiss) private var dismiss

    private var taggedStudentIds: Set<String> {
        Set(photo.tags.map(\.studentId))
    }

    private var reportSelectedIds: Set<String> {
        Set(photo.reportSelectedStudentIds)
    }

    private var taggedRosterStudents: [MobileActivityRosterStudent] {
        detail.roster.filter { taggedStudentIds.contains($0.studentId) }
    }

    private var availability: ClassroomPhotoActionAvailability {
        store.actionAvailability(for: photo)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    // Quick Actions Row
                    HStack(spacing: 10) {
                        Button {
                            Task {
                                await onSetAsCover()
                                dismiss()
                            }
                        } label: {
                            Label("Cover", systemImage: "photo.artframe")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)
                        .disabled(!availability.canSetAsCover)
                        .accessibilityIdentifier("cubby.photos.detailSetAsCoverButton")

                        Button {
                            onTapMove()
                        } label: {
                            Label("Move", systemImage: "folder")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            onTapShare()
                        } label: {
                            Label("Share", systemImage: "square.and.arrow.up")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)
                        .disabled(!availability.canShare)
                        .accessibilityIdentifier("cubby.photos.detailShareButton")
                    }

                    // Manual Photo Tag toggles
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Tagged Students")
                            .font(.headline)
                        Text("Tagging never changes manual photo counts automatically.")
                            .font(.caption)
                            .foregroundStyle(.secondary)

                        LazyVGrid(
                            columns: [GridItem(.adaptive(minimum: 120), spacing: 8)],
                            spacing: 8
                        ) {
                            ForEach(detail.roster) { student in
                                let isTagged = taggedStudentIds.contains(student.studentId)
                                Button {
                                    Task { await onToggleManualTag(student, isTagged) }
                                } label: {
                                    HStack(spacing: 8) {
                                        Image(systemName: isTagged ? "checkmark.circle.fill" : "circle")
                                            .font(.subheadline)
                                            .foregroundStyle(isTagged ? .white : .secondary)
                                        Text(student.shortName)
                                            .font(.subheadline.weight(.medium))
                                            .lineLimit(1)
                                    }
                                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                    .padding(.horizontal, 12)
                                    .background(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .fill(
                                                isTagged
                                                    ? CubbyTheme.emerald
                                                    : CubbyTheme.secondaryGroupedBackground
                                            )
                                    )
                                    .foregroundStyle(isTagged ? .white : .primary)
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("cubby.photos.tagToggle.\(student.studentId)")
                            }
                        }
                    }

                    // Optional ★ Semester Report toggle
                    if let category = detail.activity.category {
                        VStack(alignment: .leading, spacing: 10) {
                            HStack(spacing: 6) {
                                Image(systemName: "star.fill")
                                    .foregroundStyle(.yellow)
                                Text("Semester Report (\(category.label))")
                                    .font(.headline)
                            }

                            if taggedRosterStudents.isEmpty {
                                Text("Tag a student above to star this photo for their semester photo report.")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            } else {
                                ForEach(taggedRosterStudents) { student in
                                    let isStarred = reportSelectedIds.contains(student.studentId)
                                    HStack {
                                        Text(student.fullName)
                                            .font(.subheadline.weight(.medium))
                                        Spacer()
                                        Button {
                                            Task {
                                                await onToggleReportStar(student, isStarred)
                                            }
                                        } label: {
                                            Label(
                                                isStarred ? "Selected" : "★ Report",
                                                systemImage: isStarred ? "star.fill" : "star"
                                            )
                                            .font(.subheadline.weight(.semibold))
                                            .frame(minHeight: 36)
                                        }
                                        .buttonStyle(.bordered)
                                        .tint(isStarred ? .orange : CubbyTheme.emerald)
                                        .accessibilityIdentifier("cubby.photos.reportStar.\(student.studentId)")
                                    }
                                    .padding(12)
                                    .background(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .fill(CubbyTheme.secondaryGroupedBackground)
                                    )
                                }
                            }
                        }
                    }

                    Button(role: .destructive) {
                        onTapDelete()
                    } label: {
                        Label("Delete Photo", systemImage: "trash")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .padding(.top, 4)
                }
                .padding(16)
            }
            .background(CubbyTheme.groupedBackground)
            .navigationTitle(photo.originalFilename)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}
