import CoreGraphics
import CubbyClient
import Foundation
import SwiftUI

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
