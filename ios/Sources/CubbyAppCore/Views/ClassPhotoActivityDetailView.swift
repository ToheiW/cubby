import CubbyClient
import Foundation
import SwiftUI
#if canImport(PhotosUI)
import PhotosUI
#endif
#if canImport(UIKit)
import UIKit
#endif

/// Inside-Activity view (`ADR-0016`, Phase 3 Ticket 04):
/// Thin declarative shell over `@Observable` `PhotoActivityController`, which owns single-pass
/// detail loading, **Pick for Parents** selection, batch management, **Lightbox** session state,
/// and unified mutations.
struct ClassPhotoActivityDetailView: View {
    let activitySummary: MobilePhotoActivitySummary
    @Bindable var store: ClassPhotosStore
    var faceAnalysisStore: FaceAnalysisStore? = nil

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State var controller: PhotoActivityController
    #if canImport(PhotosUI)
    @State private var pickerItems: [PhotosPickerItem] = []
    #endif

    init(
        activitySummary: MobilePhotoActivitySummary,
        store: ClassPhotosStore,
        faceAnalysisStore: FaceAnalysisStore? = nil
    ) {
        self.activitySummary = activitySummary
        self.store = store
        self.faceAnalysisStore = faceAnalysisStore
        _controller = State(
            initialValue: PhotoActivityController(
                activitySummary: activitySummary,
                store: store,
                faceAnalysisStore: faceAnalysisStore
            )
        )
    }

    private let columns = [
        GridItem(.flexible(), spacing: 3),
        GridItem(.flexible(), spacing: 3),
        GridItem(.flexible(), spacing: 3),
    ]

    private var navigationTitleText: String {
        switch controller.selectionMode {
        case .none:
            return controller.activeActivity.name
        case .pickForParents:
            return "Pick for Parents"
        case .manageBatch:
            return "Select Photos"
        }
    }

    var animationForTransitions: Animation? {
        reduceMotion ? .easeInOut(duration: 0.15) : .snappy(duration: 0.24)
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            VStack(spacing: 0) {
                if controller.detail == nil, !controller.isLoading, let errorMessage = controller.errorMessage {
                    loadErrorView(message: errorMessage)
                } else {
                    if controller.selectionMode == .none {
                        activityMetadataBar
                        Divider()
                    }

                    if !controller.roster.isEmpty, controller.selectionMode == .none {
                        rosterStripHeader
                        Divider()
                    }

                    if controller.selectionMode == .none, let errorMessage = controller.errorMessage {
                        inlineErrorBanner(message: errorMessage)
                        Divider()
                    }

                    if controller.selectionMode == .none {
                        singleContextualStatusSlot
                    }

                    if controller.isLoading && controller.detail == nil {
                        ProgressView("Loading Activity…")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(CubbyTheme.groupedBackground)
                    } else if controller.selectionMode == .pickForParents {
                        pickForParentsGroupedBody
                    } else if controller.displayedPhotos.isEmpty && controller.isImportingPhotos {
                        ProgressView(controller.importingStatusText)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(CubbyTheme.groupedBackground)
                    } else if controller.displayedPhotos.isEmpty {
                        emptyPhotosState
                    } else {
                        ScrollView {
                            LazyVGrid(columns: columns, spacing: 3) {
                                ForEach(Array(controller.displayedPhotos.enumerated()), id: \.element.id) { index, photo in
                                    photoGridCell(photo, index: index, total: controller.displayedPhotos.count)
                                }
                            }
                            .padding(.vertical, 3)
                        }
                        .background(CubbyTheme.groupedBackground)
                        .refreshable {
                            await controller.loadDetail()
                        }
                    }

                    if controller.selectionMode == .pickForParents {
                        parentAlbumBottomBar
                    } else if controller.selectionMode == .manageBatch {
                        batchManageBottomBar
                    }
                }
            }

            if let toastMessage = controller.toastMessage {
                floatingToastPill(message: toastMessage)
                    .padding(.bottom, controller.selectionMode == .none ? 14 : 78)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                    .zIndex(20)
            }
        }
        .background(CubbyTheme.groupedBackground)
        .navigationTitle(navigationTitleText)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(controller.selectionMode == .none ? .visible : .hidden, for: .tabBar)
        #endif
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                switch controller.selectionMode {
                case .pickForParents:
                    Button("Done") {
                        CubbyTheme.triggerSelectionHaptic()
                        if !controller.parentSelection.selectedPhotoIds.isEmpty && !controller.hasSharedCurrentSelection {
                            controller.isDiscardParentPicksDialogPresented = true
                        } else {
                            withAnimation(animationForTransitions) {
                                controller.exitSelectionMode()
                            }
                        }
                    }
                    .font(.subheadline.weight(.semibold))
                    .accessibilityIdentifier("cubby.photos.pickForParentsToggle")

                case .manageBatch:
                    Button("Done") {
                        CubbyTheme.triggerSelectionHaptic()
                        withAnimation(animationForTransitions) {
                            controller.exitSelectionMode()
                        }
                    }
                    .font(.subheadline.weight(.semibold))

                case .none:
                    #if canImport(PhotosUI)
                    PhotosPicker(
                        selection: $pickerItems,
                        maxSelectionCount: 100,
                        matching: .images,
                        photoLibrary: .shared()
                    ) {
                        Image(systemName: "plus")
                    }
                    .onChange(of: pickerItems) { _, picked in
                        guard !picked.isEmpty else { return }
                        let batch = picked
                        pickerItems = []
                        Task { await importPickedPhotos(batch) }
                    }
                    .disabled(controller.isImportingPhotos)
                    .accessibilityLabel("Import photos")
                    .accessibilityIdentifier("cubby.photos.activityImportButton")
                    #endif

                    Menu {
                        if !controller.allPhotos.isEmpty {
                            let canPickAny = store.canPickForParents(photos: controller.allPhotos)
                            Button {
                                enterPickForParentsMode()
                            } label: {
                                Label("Pick for Parents", systemImage: "square.and.arrow.up")
                            }
                            .disabled(!canPickAny)

                            Button {
                                enterManageBatchMode()
                            } label: {
                                Label("Select Photos to Move or Delete", systemImage: "checkmark.circle")
                            }
                        }

                        Button {
                            controller.isEditSheetPresented = true
                        } label: {
                            Label("Edit Activity & Cover", systemImage: "pencil")
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityLabel("Activity options")
                    .accessibilityIdentifier("cubby.photos.activityMoreMenu")
                }
            }
        }
        .task(id: activitySummary.id) {
            await controller.onAppear()
        }
        .onChange(of: store.refreshRevision) { _, newRevision in
            Task { await controller.handleStoreRevisionChanged(newRevision) }
        }
        .onDisappear {
            controller.cancelTransientTasks()
        }
        .sheet(isPresented: $controller.isRosterSheetPresented) {
            if let current = controller.detail {
                ActivityRosterSheet(
                    detail: current,
                    store: store,
                    onUpdated: { updatedDetail in
                        controller.applyUpdatedDetail(updatedDetail)
                    }
                )
            }
        }
        .sheet(isPresented: $controller.isEditSheetPresented) {
            EditPhotoActivitySheet(store: store, activity: controller.activeActivity) { _ in
                Task { await controller.loadDetail() }
            }
        }
        .cubbyFullScreenCover(item: $controller.lightboxPresentation) { _ in
            ClassPhotoLightboxView(controller: controller)
        }
        .sheet(item: $controller.moveRequest) { request in
            MovePhotoPickerSheet(
                photoCount: request.photoIds.count,
                activities: controller.detail?.availableActivities ?? [],
                currentActivityId: controller.activeActivity.id,
                onSelectDestination: { destId in
                    Task {
                        let outcome = await controller.movePhotos(request.photoIds, to: destId)
                        if case .moved = outcome {
                            CubbyTheme.triggerSuccessHaptic()
                            announceIfAvailable(controller.toastMessage)
                        }
                    }
                }
            )
        }
        .confirmationDialog(
            deleteDialogTitle,
            isPresented: Binding(
                get: { controller.deleteRequest != nil },
                set: { if !$0 { controller.deleteRequest = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button(deleteButtonTitle, role: .destructive) {
                if let target = controller.deleteRequest {
                    controller.deleteRequest = nil
                    Task {
                        if await controller.deletePhotos(target.photoIds) != nil {
                            CubbyTheme.triggerSuccessHaptic()
                            announceIfAvailable(controller.toastMessage)
                        }
                    }
                }
            }
        } message: {
            Text(deleteDialogMessage)
        }
        .confirmationDialog(
            "Discard \(controller.parentSelection.selectedPhotoIds.count) picked photo\(controller.parentSelection.selectedPhotoIds.count == 1 ? "" : "s")?",
            isPresented: $controller.isDiscardParentPicksDialogPresented,
            titleVisibility: .visible
        ) {
            Button("Discard Picks", role: .destructive) {
                withAnimation(animationForTransitions) {
                    controller.exitSelectionMode()
                }
            }
            Button("Keep Picking", role: .cancel) {}
        } message: {
            Text("You haven’t shared these picks for parents yet.")
        }
        .cubbyNativePhotoShareSheet(payload: $controller.sharePayload) { completed in
            if completed {
                CubbyTheme.triggerSuccessHaptic()
                withAnimation(animationForTransitions) {
                    controller.handleParentShareCompleted()
                }
                announceIfAvailable(controller.toastMessage)
            }
        }
    }

    // MARK: - Compact Activity Metadata Strip

    private var activityMetadataBar: some View {
        let activeActivity = controller.activeActivity
        let photoCount = controller.allPhotos.count

        return HStack(spacing: 8) {
            HStack(spacing: 6) {
                Text(CubbyISODate.readableDateLabel(from: activeActivity.activityDate))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)

                if let category = activeActivity.category {
                    Text("·")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)

                    Text(category.label)
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(
                            Capsule().fill(CubbyTheme.color(for: category.colorToken).opacity(0.16))
                        )
                        .foregroundStyle(CubbyTheme.color(for: category.colorToken))
                }

                Text("·")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .accessibilityHidden(true)

                Text("\(photoCount) photo\(photoCount == 1 ? "" : "s")")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }
            .lineLimit(1)

            Spacer(minLength: 4)

            Button {
                CubbyTheme.triggerSelectionHaptic()
                controller.isRosterSheetPresented = true
            } label: {
                Label(
                    "Roster \(activeActivity.photographedCount)/\(activeActivity.rosteredCount)",
                    systemImage: "list.bullet.clipboard"
                )
                .font(.caption.weight(.semibold))
                .monospacedDigit()
                .foregroundStyle(CubbyTheme.accentEmphasis)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(
                "Activity Roster, \(activeActivity.photographedCount) of \(activeActivity.rosteredCount) students photographed"
            )
            .accessibilityIdentifier("cubby.photos.openRosterSheetButton")
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 44)
        .background(CubbyTheme.secondaryGroupedBackground)
    }

    // MARK: - Single Mutually-Exclusive Contextual Status Slot

    @ViewBuilder
    private var singleContextualStatusSlot: some View {
        let pendingTotals = controller.pendingFaceTotals

        if controller.isImportingPhotos {
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                Text(controller.importingStatusText)
                    .font(.caption.weight(.medium))
                Spacer()
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .background(CubbyTheme.emerald.opacity(0.10))
            .accessibilityIdentifier("cubby.photos.importingBanner")
            Divider()
        } else if controller.shouldShowFaceProgressBar, let faceStore = faceAnalysisStore {
            ActivityFaceProgressBarView(
                phase: controller.facePhase,
                onPause: {
                    Task { await faceStore.pauseAnalysis(activityId: controller.activityId) }
                },
                onResume: {
                    Task { await faceStore.resumeAnalysis(activityId: controller.activityId) }
                }
            )
            Divider()
        } else if !controller.displayedPhotos.isEmpty,
                  (pendingTotals.suggestions + pendingTotals.reviews) > 0
        {
            ActivityFaceReviewLauncherBanner(
                suggestionCount: pendingTotals.suggestions,
                reviewCount: pendingTotals.reviews,
                onLaunchReview: {
                    controller.openLightbox(mode: .reviewFaces)
                }
            )
        } else if controller.displayedUntaggedCount > 0 {
            ActivityUntaggedReviewLauncherBanner(
                untaggedCount: controller.displayedUntaggedCount,
                missingStudentCount: Int(controller.activeActivity.missingCount),
                onLaunchReview: {
                    controller.openLightbox(mode: .reviewUntagged)
                }
            )
        }
    }

    private func inlineErrorBanner(message: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.caption)
                .foregroundStyle(.red)
                .accessibilityHidden(true)

            Text(message)
                .font(.footnote)
                .foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 4)

            Button {
                withAnimation(animationForTransitions) {
                    controller.errorMessage = nil
                }
            } label: {
                Image(systemName: "xmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss error")
        }
        .padding(.leading, 14)
        .padding(.trailing, 4)
        .padding(.vertical, 4)
        .background(Color.red.opacity(0.08))
    }

    // MARK: - 3-Column Photo Grid Cell (Normal & Batch Manage Modes)

    private func photoGridCell(
        _ photo: MobileClassroomPhoto,
        index: Int,
        total: Int
    ) -> some View {
        let availability = store.actionAvailability(for: photo)
        let isManage = controller.selectionMode == .manageBatch
        let isBatchSelected = controller.batchSelectedPhotoIds.contains(photo.id)
        let isReportStarred = !photo.reportSelectedStudentIds.isEmpty
        let isCover = controller.currentCoverPhotoId == photo.id
        let pendingCounts = !isManage
            ? PhotoLightboxSession.pendingCounts(
                for: photo,
                canRunFaceAnalysis: availability.canRunFaceAnalysis,
                suggestionsByPhoto: controller.suggestionsByPhoto,
                reviewQueue: controller.reviewQueue
            )
            : (suggestions: 0, reviews: 0)
        let pendingTotal = pendingCounts.suggestions + pendingCounts.reviews

        let tileAccessibilityLabel: String = {
            var parts: [String] = ["Photo \(index + 1) of \(total)"]
            if isCover {
                parts.append("Activity Cover")
            }
            if !photo.tags.isEmpty {
                let names = photo.tags.map(\.studentShortName).joined(separator: ", ")
                parts.append("tagged \(names)")
            } else {
                parts.append("untagged")
            }
            if isReportStarred {
                parts.append("starred for report")
            }
            if pendingTotal > 0 {
                parts.append("\(pendingTotal) face\(pendingTotal == 1 ? "" : "s") to review")
            }
            if availability.fileState != .available, let placeholder = availability.placeholderTitle {
                parts.append(placeholder)
            }
            if isManage {
                parts.append(isBatchSelected ? "selected" : "not selected")
            }
            return parts.joined(separator: ", ")
        }()

        return Button {
            if isManage {
                CubbyTheme.triggerSelectionHaptic()
                controller.toggleBatchSelection(photoId: photo.id)
            } else {
                controller.openLightbox(mode: .browse(initialPhotoId: photo.id))
            }
        } label: {
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .overlay {
                    if availability.fileState == .available {
                        ClassroomPhotoThumbnailView(
                            localFilePath: photo.localFilePath,
                            maxPixelSize: 280
                        )
                    } else {
                        ClassroomPhotoUnavailablePlaceholderView(
                            photo: photo,
                            style: .tile
                        )
                    }
                }
                .clipped()
                .overlay(alignment: .topLeading) {
                    if !photo.tags.isEmpty {
                        let label = photo.tags.count == 1
                            ? photo.tags[0].studentShortName
                            : "\(photo.tags[0].studentShortName) +\(photo.tags.count - 1)"
                        Text(label)
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.white)
                            .lineLimit(1)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(Capsule().fill(CubbyTheme.photoOverlayScrim))
                            .padding(5)
                    } else if pendingTotal == 0 && !isManage {
                        HStack(spacing: 4) {
                            Circle()
                                .fill(CubbyTheme.warning)
                                .frame(width: 6, height: 6)
                            Text("Untagged")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.white)
                                .lineLimit(1)
                        }
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(CubbyTheme.photoOverlayScrim))
                        .padding(5)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                    }
                }
                .overlay(alignment: .topTrailing) {
                    if isManage {
                        selectionBadge(isSelected: isBatchSelected)
                            .padding(6)
                    } else if isReportStarred {
                        Image(systemName: "star.fill")
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(.yellow)
                            .padding(5)
                            .background(Circle().fill(CubbyTheme.photoOverlayScrim))
                            .padding(5)
                    }
                }
                .overlay(alignment: .bottomLeading) {
                    if isCover && !isManage {
                        Text("Cover")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(CubbyTheme.photoOverlayScrim))
                            .padding(5)
                    }
                }
                .overlay(alignment: .bottomTrailing) {
                    if pendingTotal > 0 {
                        PhotoCardPendingFaceBadge(
                            suggestionCount: pendingCounts.suggestions,
                            reviewCount: pendingCounts.reviews
                        )
                    }
                }
                .overlay {
                    if isManage && isBatchSelected {
                        Rectangle()
                            .strokeBorder(CubbyTheme.emerald, lineWidth: 3)
                    }
                }
        }
        .buttonStyle(.plain)
        .contextMenu {
            if !isManage {
                Button {
                    Task {
                        if await controller.setAsCover(photo) {
                            CubbyTheme.triggerSuccessHaptic()
                            announceIfAvailable(controller.toastMessage)
                        }
                    }
                } label: {
                    Label("Set as Cover", systemImage: "photo.artframe")
                }
                .disabled(!availability.canSetAsCover)

                Button {
                    controller.moveRequest = PhotoActivityController.MovePhotosRequest(photoIds: [photo.id])
                } label: {
                    Label("Move to Activity…", systemImage: "folder")
                }

                Button(role: .destructive) {
                    controller.deleteRequest = PhotoActivityController.DeletePhotosRequest(photoIds: [photo.id])
                } label: {
                    Label("Delete Photo", systemImage: "trash")
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tileAccessibilityLabel)
        .accessibilityAddTraits(isManage && isBatchSelected ? .isSelected : [])
        .accessibilityIdentifier("cubby.photos.gridCell.\(photo.id)")
    }

    func selectionBadge(isSelected: Bool) -> some View {
        ZStack {
            Circle()
                .fill(isSelected ? CubbyTheme.emerald : CubbyTheme.photoOverlayScrim)
                .frame(width: 24, height: 24)
            Circle()
                .strokeBorder(Color.white.opacity(0.92), lineWidth: 1.75)
                .frame(width: 24, height: 24)
            if isSelected {
                Image(systemName: "checkmark")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.white)
            }
        }
    }

    // MARK: - Bottom Selection Bars

    private var parentAlbumBottomBar: some View {
        let cov = controller.parentCoverage
        return VStack(spacing: 0) {
            Divider()
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(cov.selectedPhotoCount) photo\(cov.selectedPhotoCount == 1 ? "" : "s") picked")
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                    if cov.selectedPhotoCount > 0 {
                        Button("Clear picks") {
                            CubbyTheme.triggerSelectionHaptic()
                            withAnimation(animationForTransitions) {
                                controller.clearParentSelection()
                            }
                        }
                        .font(.caption.weight(.medium))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                    } else {
                        Text("Tap photos in each row")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Spacer()

                Button {
                    if controller.prepareParentSharePayload() {
                        CubbyTheme.triggerLightImpactHaptic()
                    }
                } label: {
                    Label("Share for Parents", systemImage: "square.and.arrow.up")
                        .font(.subheadline.weight(.semibold))
                        .frame(minHeight: 36)
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .disabled(cov.shareFileURLs.isEmpty)
                .accessibilityIdentifier("cubby.photos.parentShareButton")
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(CubbyTheme.secondaryGroupedBackground)
        }
    }

    private var batchManageBottomBar: some View {
        let count = controller.batchSelectedPhotoIds.count
        return VStack(spacing: 0) {
            Divider()
            HStack(spacing: 12) {
                Text("\(count) selected")
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()

                Spacer()

                Button {
                    controller.moveRequest = PhotoActivityController.MovePhotosRequest(
                        photoIds: Array(controller.batchSelectedPhotoIds)
                    )
                } label: {
                    Label("Move", systemImage: "folder")
                        .font(.subheadline.weight(.semibold))
                        .frame(minHeight: 34)
                }
                .buttonStyle(.bordered)
                .disabled(count == 0)

                Button(role: .destructive) {
                    controller.deleteRequest = PhotoActivityController.DeletePhotosRequest(
                        photoIds: Array(controller.batchSelectedPhotoIds)
                    )
                } label: {
                    Label("Delete", systemImage: "trash")
                        .font(.subheadline.weight(.semibold))
                        .frame(minHeight: 34)
                }
                .buttonStyle(.bordered)
                .disabled(count == 0)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(CubbyTheme.secondaryGroupedBackground)
        }
    }

    // MARK: - Empty, Error & Floating Toast Views

    private func loadErrorView(message: String) -> some View {
        ContentUnavailableView {
            Label("Couldn’t Load Activity", systemImage: "exclamationmark.triangle")
        } description: {
            Text(message)
        } actions: {
            Button("Try Again") {
                Task { await controller.loadDetail() }
            }
            .buttonStyle(.borderedProminent)
            .tint(CubbyTheme.emerald)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(CubbyTheme.groupedBackground)
    }

    private var emptyPhotosState: some View {
        VStack(spacing: 14) {
            Image(systemName: emptyPhotosIcon)
                .font(.largeTitle)
                .foregroundStyle(CubbyTheme.emerald)
                .accessibilityHidden(true)

            Text(emptyPhotosTitle)
                .font(.headline)

            Text(emptyPhotosSubtitle)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 280)

            if controller.photoFilter == .all {
                #if canImport(PhotosUI)
                PhotosPicker(
                    selection: $pickerItems,
                    maxSelectionCount: 100,
                    matching: .images,
                    photoLibrary: .shared()
                ) {
                    Label("Import Photos", systemImage: "plus")
                        .font(.subheadline.weight(.semibold))
                        .frame(minWidth: 180, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .disabled(controller.isImportingPhotos)
                .padding(.top, 4)
                #endif
            } else {
                Button("Show All Photos") {
                    CubbyTheme.triggerSelectionHaptic()
                    withAnimation(animationForTransitions) {
                        controller.photoFilter = .all
                    }
                }
                .font(.subheadline.weight(.semibold))
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .padding(.top, 4)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(CubbyTheme.groupedBackground)
    }

    private var emptyPhotosIcon: String {
        switch controller.photoFilter {
        case .all:
            return "photo.badge.plus"
        case .untagged:
            return "checkmark.circle"
        case .student:
            return "person.crop.rectangle"
        }
    }

    private var emptyPhotosTitle: String {
        switch controller.photoFilter {
        case .all:
            return "No Photos Yet"
        case .untagged:
            return "All Photos Tagged"
        case .student:
            return "No Photos Tagged with \(controller.filteredStudent?.shortName ?? "Student")"
        }
    }

    private var emptyPhotosSubtitle: String {
        switch controller.photoFilter {
        case .all:
            return "Import classroom photos directly from your Photo Library to track student coverage."
        case .untagged:
            return "Every photo in this Activity has at least one student tagged."
        case .student:
            return "Show all photos to see every shot in this Activity."
        }
    }

    private func floatingToastPill(message: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "checkmark.circle.fill")
                .font(.subheadline)
                .foregroundStyle(CubbyTheme.emerald)
                .accessibilityHidden(true)

            Text(message)
                .font(.caption.weight(.medium))
                .foregroundStyle(.white)
                .lineLimit(2)

            Button {
                withAnimation(animationForTransitions) {
                    controller.dismissToast()
                }
            } label: {
                Image(systemName: "xmark")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.white.opacity(0.8))
                    .frame(minWidth: 36, minHeight: 36)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss notification")
        }
        .padding(.leading, 14)
        .padding(.trailing, 4)
        .padding(.vertical, 4)
        .background(Capsule().fill(Color.black.opacity(0.86)))
        .shadow(color: .black.opacity(0.22), radius: 8, y: 4)
        .padding(.horizontal, 16)
    }

    // MARK: - Mode Helpers & Delete Copy

    private var deleteDialogTitle: String {
        let count = controller.deleteRequest?.photoIds.count ?? 1
        return count == 1 ? "Delete photo from Cubby?" : "Delete \(count) photos from Cubby?"
    }

    private var deleteButtonTitle: String {
        let count = controller.deleteRequest?.photoIds.count ?? 1
        return count == 1 ? "Delete Photo" : "Delete \(count) Photos"
    }

    private var deleteDialogMessage: String {
        let count = controller.deleteRequest?.photoIds.count ?? 1
        return count == 1
            ? "Removes this photo and any Photo Tags or Report selections from Cubby. Your original Photo Library copy stays untouched."
            : "Removes these photos and any Photo Tags or Report selections from Cubby. Your original Photo Library copies stay untouched."
    }

    func enterPickForParentsMode() {
        withAnimation(animationForTransitions) {
            if controller.enterPickForParentsMode() {
                CubbyTheme.triggerSelectionHaptic()
            }
        }
    }

    private func enterManageBatchMode() {
        CubbyTheme.triggerSelectionHaptic()
        withAnimation(animationForTransitions) {
            controller.enterManageBatchMode()
        }
    }

    private func announceIfAvailable(_ message: String?) {
        #if canImport(UIKit)
        if let message {
            UIAccessibility.post(notification: .announcement, argument: message)
        }
        #endif
    }

    #if canImport(PhotosUI)
    private func importPickedPhotos(_ items: [PhotosPickerItem]) async {
        controller.errorMessage = nil
        controller.dismissToast()
        controller.setImportProgress(PhotoActivityController.PhotoImportProgress(completed: 0, total: items.count))
        defer { controller.setImportProgress(nil) }
        do {
            let outcome = try await ClassroomPhotosPickerImporter.importItems(
                items,
                activityId: controller.activityId,
                store: store,
                onProgress: { completed, total in
                    controller.setImportProgress(
                        PhotoActivityController.PhotoImportProgress(completed: completed, total: total)
                    )
                }
            )
            await controller.finishImport(
                importedCount: outcome.imported.count,
                skippedDuplicateCount: outcome.skippedDuplicateCount
            )
            if !outcome.imported.isEmpty {
                CubbyTheme.triggerSuccessHaptic()
            }
            announceIfAvailable(controller.toastMessage)
        } catch {
            controller.errorMessage = error.localizedDescription
        }
    }
    #endif
}
