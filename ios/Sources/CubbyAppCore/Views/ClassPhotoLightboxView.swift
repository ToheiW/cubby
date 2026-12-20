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

/// Thin declarative fullscreen viewer backed by the shared `PhotoActivityController`.
struct ClassPhotoLightboxView: View {
    @Bindable var controller: PhotoActivityController

    /// Pure transient gesture drag offset for swipe-to-dismiss.
    @State private var verticalDismissOffset: CGFloat = 0

    private var session: PhotoLightboxSession? {
        controller.lightboxSession
    }

    private var isChromeHidden: Bool {
        session?.isChromeHidden ?? false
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
                                if !isChromeHidden {
                                    topChromeBar
                                        .transition(.move(edge: .top).combined(with: .opacity))
                                }
                                photoStageArea
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)

                            if !isChromeHidden {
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
                            if !isChromeHidden {
                                topChromeBar
                                    .transition(.move(edge: .top).combined(with: .opacity))
                            }

                            photoStageArea

                            if !isChromeHidden {
                                taggingTrayContent
                                    .background(Color(white: 0.11).ignoresSafeArea(edges: .bottom))
                                    .transition(.move(edge: .bottom).combined(with: .opacity))
                            }
                        }
                    }
                }
                .offset(y: verticalDismissOffset)
                .opacity(dismissOpacity)
                .animation(.easeInOut(duration: 0.18), value: isChromeHidden)
            }
        }
        #if os(iOS)
        .statusBarHidden(isChromeHidden)
        #endif
        .preferredColorScheme(.dark)
        .sheet(isPresented: $controller.isLightboxTagsSheetPresented) {
            if let currentPhoto = controller.currentLightboxPhoto,
               let detail = controller.detail
            {
                LightboxTagsAndActionsSheet(
                    photo: currentPhoto,
                    detail: detail,
                    store: controller.store,
                    onToggleManualTag: { student, currentlyTagged in
                        if await controller.toggleManualTag(
                            photo: currentPhoto,
                            student: student,
                            currentlyTagged: currentlyTagged
                        ) {
                            CubbyTheme.triggerSelectionHaptic()
                        }
                    },
                    onToggleReportStar: { student, currentlyStarred in
                        let outcome = await controller.toggleReportStar(
                            photo: currentPhoto,
                            student: student,
                            currentlyStarred: currentlyStarred
                        )
                        switch outcome {
                        case .selected:
                            CubbyTheme.triggerSuccessHaptic()
                        case .unselected:
                            CubbyTheme.triggerSelectionHaptic()
                        case .needsFourthPhotoConfirmation, .failed:
                            break
                        }
                    },
                    onSetAsCover: {
                        if await controller.setAsCover(currentPhoto, fromLightbox: true) {
                            CubbyTheme.triggerSuccessHaptic()
                        }
                    },
                    onTapMove: {
                        controller.isLightboxTagsSheetPresented = false
                        controller.isLightboxMoveSheetPresented = true
                    },
                    onTapShare: {
                        controller.prepareCurrentPhotoSharePayload()
                    },
                    onTapDelete: {
                        controller.isLightboxTagsSheetPresented = false
                        controller.isLightboxConfirmingDelete = true
                    }
                )
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
            }
        }
        .sheet(item: $controller.notListedReviewItem) { item in
            let taggedIds = Set(controller.photosById[item.photoId]?.tags.map(\.studentId) ?? [])
            NotListedStudentPickerSheet(
                item: item,
                roster: controller.roster,
                alreadyTaggedStudentIds: taggedIds,
                onResolve: { pickedStudentId in
                    Task {
                        let ok = await controller.resolveNotListed(item, pickedStudentId: pickedStudentId)
                        if ok {
                            CubbyTheme.triggerSuccessHaptic()
                        }
                    }
                }
            )
        }
        .sheet(isPresented: $controller.isLightboxMoveSheetPresented) {
            if let currentPhoto = controller.currentLightboxPhoto,
               let detail = controller.detail
            {
                MovePhotoPickerSheet(
                    photo: currentPhoto,
                    activities: detail.availableActivities,
                    currentActivityId: detail.activity.id,
                    onSelectDestination: { destId in
                        Task {
                            let outcome = await controller.movePhotos(
                                [currentPhoto.id],
                                to: destId,
                                fromLightbox: true
                            )
                            if case .moved = outcome {
                                CubbyTheme.triggerSuccessHaptic()
                            }
                        }
                    }
                )
            }
        }
        .confirmationDialog(
            "Delete this photo?",
            isPresented: $controller.isLightboxConfirmingDelete,
            titleVisibility: .visible
        ) {
            if let currentPhoto = controller.currentLightboxPhoto {
                Button("Delete Photo", role: .destructive) {
                    Task {
                        if await controller.deletePhotos([currentPhoto.id], fromLightbox: true) != nil {
                            CubbyTheme.triggerSuccessHaptic()
                        }
                    }
                }
            }
        }
        .alert(
            "Add 4th Photo?",
            isPresented: Binding(
                get: { controller.pendingFourthConfirm != nil },
                set: { if !$0 { controller.pendingFourthConfirm = nil } }
            ),
            presenting: controller.pendingFourthConfirm
        ) { req in
            Button("Add Photo") {
                Task {
                    if await controller.confirmFourthReportPhoto(
                        photoId: req.photoId,
                        studentId: req.studentId
                    ) {
                        CubbyTheme.triggerSuccessHaptic()
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: { req in
            Text(
                "\(req.studentName) already has \(req.currentCount) photos selected in \(controller.activeActivity.name). Add a 4th photo?"
            )
        }
        .cubbyNativePhotoShareSheet(payload: $controller.sharePayload)
        .accessibilityIdentifier("cubby.photos.lightbox")
    }

    private var dismissOpacity: Double {
        let progress = min(1.0, abs(verticalDismissOffset) / 260.0)
        return max(0.35, 1.0 - progress * 0.55)
    }

    // MARK: - Top Chrome Bar

    private var topChromeBar: some View {
        let orderedPhotos = controller.orderedLightboxPhotos
        let isFocused = session?.isFocusedOnFace ?? false
        let mode = session?.mode
        let totalPending = controller.totalPendingFacesCount

        return HStack(spacing: 10) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                controller.dismissLightbox()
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

            if let idx = controller.currentLightboxPhotoIndex {
                VStack(spacing: 1) {
                    Text("\(idx + 1) / \(orderedPhotos.count)")
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(.white)
                    if mode == .reviewFaces && totalPending > 0 {
                        Text("\(totalPending) face\(totalPending == 1 ? "" : "s") left")
                            .font(.caption2.weight(.medium))
                            .monospacedDigit()
                            .foregroundStyle(.white.opacity(0.7))
                    } else if mode == .reviewUntagged {
                        let remainingUntagged = orderedPhotos.filter { $0.tags.isEmpty }.count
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

            if controller.selectedFaceBox != nil {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    withAnimation(.spring(response: 0.28, dampingFraction: 0.86)) {
                        controller.toggleLightboxFocusOnFace()
                    }
                } label: {
                    Label(
                        isFocused ? "Fit" : "Focus",
                        systemImage: isFocused
                            ? "arrow.down.right.and.arrow.up.left"
                            : "viewfinder"
                    )
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 38)
                    .background(
                        Capsule().fill(
                            isFocused
                                ? CubbyTheme.emerald
                                : Color.white.opacity(0.14)
                        )
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.photos.lightboxFocusToggle")
            }

            if controller.currentLightboxPhoto != nil {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    controller.isLightboxTagsSheetPresented = true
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
        let orderedPhotos = controller.orderedLightboxPhotos

        return ZStack(alignment: .top) {
            if orderedPhotos.isEmpty {
                VStack(spacing: 12) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 46))
                        .foregroundStyle(CubbyTheme.emerald)
                    Text("No Photos to Review")
                        .font(.headline)
                        .foregroundStyle(.white)
                    Button("Done") { controller.dismissLightbox() }
                        .buttonStyle(.borderedProminent)
                        .tint(CubbyTheme.emerald)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                let selectionBinding = Binding<String>(
                    get: { session?.currentPhotoId ?? orderedPhotos[0].id },
                    set: { newId in
                        controller.selectLightboxPhoto(newId)
                    }
                )

                #if os(iOS)
                TabView(selection: selectionBinding) {
                    ForEach(orderedPhotos) { photo in
                        photoPageView(photo)
                            .tag(photo.id)
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: .never))
                .scrollDisabled(controller.isCurrentPhotoZoomed)
                #else
                if let currentPhoto = controller.currentLightboxPhoto {
                    ZStack {
                        photoPageView(currentPhoto)
                        HStack {
                            if let idx = controller.currentLightboxPhotoIndex, idx > 0 {
                                Button {
                                    selectionBinding.wrappedValue = orderedPhotos[idx - 1].id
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
                            if let idx = controller.currentLightboxPhotoIndex, idx < orderedPhotos.count - 1 {
                                Button {
                                    selectionBinding.wrappedValue = orderedPhotos[idx + 1].id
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
                if let statusToast = controller.lightboxStatusToast {
                    Text(statusToast)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(CubbyTheme.emerald.opacity(0.92)))
                        .transition(.opacity)
                }
                if let errorMessage = controller.lightboxErrorMessage {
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
                guard !controller.isCurrentPhotoZoomed else { return }
                let dy = value.translation.height
                let dx = abs(value.translation.width)
                guard dy > 0, dy > dx * 1.35 else { return }
                verticalDismissOffset = dy
            }
            .onEnded { value in
                guard !controller.isCurrentPhotoZoomed else {
                    verticalDismissOffset = 0
                    return
                }
                let dy = value.translation.height
                let dx = abs(value.translation.width)
                if dy > 95, dy > dx * 1.3 {
                    controller.dismissLightbox()
                } else {
                    withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                        verticalDismissOffset = 0
                    }
                }
            }
    }

    @ViewBuilder
    private func photoPageView(_ photo: MobileClassroomPhoto) -> some View {
        let availability = controller.store.actionAvailability(for: photo)
        let isActivePage = (photo.id == session?.currentPhotoId)
        let boxes = controller.faceBoxes(for: photo)

        if availability.fileState == .available {
            LightboxZoomablePhotoStage(
                localFilePath: photo.localFilePath,
                faceBoxes: isChromeHidden ? [] : boxes,
                selectedBoxId: isActivePage ? session?.selectedFaceBoxId : nil,
                isFocusedOnFace: isActivePage ? (session?.isFocusedOnFace ?? false) : false,
                onSelectBox: { boxId in
                    CubbyTheme.triggerSelectionHaptic()
                    controller.selectLightboxFaceBox(boxId)
                },
                onTapEmptySpace: {
                    controller.handleLightboxEmptyTap()
                },
                onZoomStateChanged: { zoomed in
                    if isActivePage {
                        controller.handleLightboxZoomChanged(zoomed)
                    }
                }
            )
        } else {
            ClassroomPhotoUnavailablePlaceholderView(photo: photo, style: .detail)
                .padding(24)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
                .onTapGesture {
                    controller.handleLightboxEmptyTap()
                }
        }
    }

    // MARK: - Bottom / Side Thumb-Friendly Tagging Tray

    private var taggingTrayContent: some View {
        let currentBoxes = controller.currentLightboxPhotoBoxes

        return VStack(alignment: .leading, spacing: 12) {
            if session?.isReviewComplete == true {
                reviewCompleteTrayCard
            } else if let currentPhoto = controller.currentLightboxPhoto {
                if currentBoxes.count > 1 {
                    faceCycleHeader(boxes: currentBoxes)
                }

                if let selectedFaceBox = controller.selectedFaceBox {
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
        let currentIdx = boxes.firstIndex(where: { $0.id == session?.selectedFaceBoxId })
        let label = currentIdx.map { "Face \($0 + 1) of \(boxes.count)" } ?? "\(boxes.count) faces detected"

        return HStack(spacing: 8) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                controller.cycleLightboxFace(step: -1)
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
                controller.cycleLightboxFace(step: 1)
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
                controller.dismissLightbox()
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
        let totalPending = controller.totalPendingFacesCount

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

                    if totalPending > 0 {
                        Text("\(totalPending) left")
                            .font(.caption.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(.white.opacity(0.65))
                    }
                }

                HStack(spacing: 8) {
                    Button {
                        Task {
                            if await controller.acceptSuggestion(suggestion) {
                                CubbyTheme.triggerSuccessHaptic()
                            }
                        }
                    } label: {
                        Text("Tag \(suggestion.studentShortName) ✓")
                            .font(.subheadline.weight(.bold))
                            .lineLimit(1)
                            .frame(maxWidth: .infinity, minHeight: 46)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.emerald)
                    .disabled(controller.isMutating)
                    .accessibilityIdentifier("cubby.photos.lightboxAcceptSuggestion")

                    Button {
                        Task {
                            if await controller.rejectSuggestion(suggestion) {
                                CubbyTheme.triggerSelectionHaptic()
                            }
                        }
                    } label: {
                        Text("Not \(suggestion.studentShortName)")
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            .padding(.horizontal, 6)
                            .frame(minHeight: 46)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(controller.isMutating)
                    .accessibilityIdentifier("cubby.photos.lightboxRejectSuggestion")

                    Button(role: .destructive) {
                        Task {
                            if await controller.dismissFaceBox(
                                photoId: photo.id,
                                faceBox: suggestion.faceBox
                            ) {
                                CubbyTheme.triggerSelectionHaptic()
                            }
                        }
                    } label: {
                        Image(systemName: "xmark")
                            .font(.subheadline.weight(.bold))
                            .frame(width: 46, height: 46)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(controller.isMutating)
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

                    if totalPending > 0 {
                        Text("\(totalPending) left")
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
                                    if await controller.acceptReviewCandidate(
                                        reviewItem,
                                        studentId: candidate.studentId
                                    ) {
                                        CubbyTheme.triggerSuccessHaptic()
                                    }
                                }
                            } label: {
                                Text(candidate.studentShortName)
                                    .font(.subheadline.weight(.bold))
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity, minHeight: 46)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(CubbyTheme.emerald)
                            .disabled(controller.isMutating)
                            .accessibilityIdentifier("cubby.photos.reviewCandidate.\(candidate.studentId)")
                        }
                    }
                }

                HStack(spacing: 8) {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        controller.notListedReviewItem = reviewItem
                    } label: {
                        Text("Not listed…")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(controller.isMutating)
                    .accessibilityIdentifier("cubby.photos.reviewNotListedButton")

                    Button(role: .destructive) {
                        Task {
                            if await controller.dismissFaceBox(
                                photoId: photo.id,
                                faceBox: reviewItem.faceBox
                            ) {
                                CubbyTheme.triggerSelectionHaptic()
                            }
                        }
                    } label: {
                        Text("Dismiss")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .disabled(controller.isMutating)
                    .accessibilityIdentifier("cubby.photos.reviewDismissButton")
                }
            }

        case .confirmedTag(let tag, let box):
            let isStarred = photo.reportSelectedStudentIds.contains(tag.studentId)
            let rosterStudent = controller.roster.first(where: { $0.studentId == tag.studentId })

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
                    if controller.activeActivity.category != nil, let student = rosterStudent {
                        Button {
                            Task {
                                let outcome = await controller.toggleReportStar(
                                    photo: photo,
                                    student: student,
                                    currentlyStarred: isStarred
                                )
                                switch outcome {
                                case .selected:
                                    CubbyTheme.triggerSuccessHaptic()
                                case .unselected:
                                    CubbyTheme.triggerSelectionHaptic()
                                case .needsFourthPhotoConfirmation, .failed:
                                    break
                                }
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
                        .disabled(controller.isMutating)
                        .accessibilityIdentifier("cubby.photos.lightboxReportStar.\(student.studentId)")
                    }

                    Button(role: .destructive) {
                        if let student = rosterStudent {
                            Task {
                                if await controller.toggleManualTag(
                                    photo: photo,
                                    student: student,
                                    currentlyTagged: true
                                ) {
                                    CubbyTheme.triggerSelectionHaptic()
                                    controller.selectLightboxFaceBox(nil)
                                }
                            }
                        }
                    } label: {
                        Text("Remove Tag")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(.red)
                    .disabled(controller.isMutating || rosterStudent == nil)
                    .accessibilityIdentifier("cubby.photos.lightboxRemoveTag")
                }
            }
        }
    }

    private func restingSummaryTrayCard(photo: MobileClassroomPhoto) -> some View {
        let tagNames = photo.tags.map(\.studentShortName)
        let nextPending = controller.nextPendingPhoto(excluding: photo.id)

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                if tagNames.isEmpty {
                    Text(
                        controller.currentLightboxPhotoBoxes.isEmpty
                            ? "No faces detected on this photo"
                            : "Tap a face box to tag"
                    )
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

                if nextPending != nil {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        controller.jumpToNextPendingPhoto()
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
                controller.isLightboxTagsSheetPresented = true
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
