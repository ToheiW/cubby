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
/// - Compact Activity metadata strip (date, category badge, photo count, and 44pt **Roster** trigger).
/// - Top horizontal **Missing / Roster Strip** (students with `0` surfaced first; explicit **Pick for
///   Parents** entry button; tapping a tagged student filters the grid; tapping an untagged student
///   explains manual count vs. Photo Tags without a dead-end empty screen).
/// - Single mutually-exclusive status slot (import progress, CoreML face progress, or face review
///   launcher) plus auto-dismissing floating toasts so the photo grid stays generous.
/// - **Pick for Parents** mode grouping each student's photos into horizontal rows (`Need` first,
///   then `✓` covered, plus trailing untagged photos) with live cross-row group-photo coverage,
///   `Need only` filter, smooth jump-to-row chips, hidden Tab Bar, and one-tap native Share Sheet.
/// - Batch **Select Photos to Move or Delete** mode accessible from `⋯`.
/// - Redesigned **Activity Roster** sheet with `Needs Photos` / `Photographed` sections, 44pt
///   optimistic steppers, inline **Sync Counts**, and standard top-right `Done`.
struct ClassPhotoActivityDetailView: View {
    let activitySummary: MobilePhotoActivitySummary
    @Bindable var store: ClassPhotosStore
    var faceAnalysisStore: FaceAnalysisStore? = nil

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private enum SelectionMode: Equatable {
        case none
        case pickForParents
        case manageBatch
    }

    private struct PhotoImportProgress: Equatable {
        let completed: Int
        let total: Int
    }

    private struct MovePhotosRequest: Identifiable {
        let id = UUID()
        let photoIds: [String]
    }

    private struct DeletePhotosRequest: Identifiable {
        let id = UUID()
        let photoIds: [String]
    }

    @State private var detail: PhotoActivityDetailView?
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State var photoFilter: ActivityPhotoFilter = .all
    @State var untaggedHintStudentId: String?
    @State private var selectionMode: SelectionMode = .none
    @State var parentSelection = ParentAlbumSelection()
    @State var parentsRowOrder: [String] = []
    @State var parentsUncoveredOnly = false
    @State var hasSharedCurrentSelection = false
    @State private var isDiscardParentPicksDialogPresented = false
    @State private var batchSelectedPhotoIds: Set<String> = []
    @State private var sharePayload: ShareBatchPayload?
    @State var isRosterSheetPresented = false
    @State private var isEditSheetPresented = false
    @State private var lightboxPresentation: PhotoLightboxPresentation?
    @State private var moveRequest: MovePhotosRequest?
    @State private var deleteRequest: DeletePhotosRequest?
    @State private var currentCoverPhotoId: String?
    @State private var toastMessage: String?
    @State private var toastDismissTask: Task<Void, Never>?
    @State private var importProgress: PhotoImportProgress?
    @State private var loadGeneration: UInt64 = 0
    #if canImport(PhotosUI)
    @State private var pickerItems: [PhotosPickerItem] = []
    #endif

    private let columns = [
        GridItem(.flexible(), spacing: 3),
        GridItem(.flexible(), spacing: 3),
        GridItem(.flexible(), spacing: 3),
    ]

    var activeActivity: MobilePhotoActivitySummary {
        detail?.activity ?? activitySummary
    }

    var allPhotos: [MobileClassroomPhoto] {
        detail?.photos ?? []
    }

    var roster: [MobileActivityRosterStudent] {
        detail?.roster ?? []
    }

    var parentCoverage: ParentAlbumCoverageSummary {
        parentSelection.coverage(photos: allPhotos, roster: roster)
    }

    var parentGroupedRows: ParentAlbumGroupedRows {
        parentSelection.groupedRows(
            photos: allPhotos,
            roster: roster,
            rowOrder: parentsRowOrder,
            uncoveredOnly: parentsUncoveredOnly
        )
    }

    var untaggedPhotoCount: Int {
        allPhotos.reduce(0) { $0 + ($1.tags.isEmpty ? 1 : 0) }
    }

    private var displayedPhotos: [MobileClassroomPhoto] {
        photoFilter.apply(to: allPhotos)
    }

    private var displayedUntaggedCount: Int {
        displayedPhotos.reduce(0) { $0 + ($1.tags.isEmpty ? 1 : 0) }
    }

    var filteredStudent: MobileActivityRosterStudent? {
        guard let filterStudentId = photoFilter.studentId else { return nil }
        return roster.first(where: { $0.studentId == filterStudentId })
    }

    var untaggedHintStudent: MobileActivityRosterStudent? {
        guard let untaggedHintStudentId else { return nil }
        return roster.first(where: { $0.studentId == untaggedHintStudentId })
    }

    private var facePhase: FaceAnalysisPhase {
        faceAnalysisStore?.phase(for: activitySummary.id) ?? .idle
    }

    private var suggestionsByPhoto: [String: [MobileActivityFaceSuggestion]] {
        faceAnalysisStore?.suggestionsByPhoto(for: activitySummary.id) ?? [:]
    }

    private var reviewQueue: [MobileActivityReviewQueueItem] {
        faceAnalysisStore?.reviewQueue(for: activitySummary.id) ?? []
    }

    private var isImportingPhotos: Bool {
        importProgress != nil || store.isImporting
    }

    private var importingStatusText: String {
        guard let progress = importProgress else {
            return "Importing photos…"
        }
        if progress.total <= 1 {
            return "Importing photo…"
        }
        if progress.completed < progress.total {
            return "Preparing photo \(progress.completed + 1) of \(progress.total)…"
        }
        return "Saving \(progress.total) photos…"
    }

    private var pendingFaceTotals: (suggestions: Int, reviews: Int) {
        displayedPhotos.reduce(into: (suggestions: 0, reviews: 0)) { acc, photo in
            let counts = PhotoLightboxSession.pendingCounts(
                for: photo,
                canRunFaceAnalysis: store.actionAvailability(for: photo).canRunFaceAnalysis,
                suggestionsByPhoto: suggestionsByPhoto,
                reviewQueue: reviewQueue
            )
            acc.suggestions += counts.suggestions
            acc.reviews += counts.reviews
        }
    }

    private var navigationTitleText: String {
        switch selectionMode {
        case .none:
            return activeActivity.name
        case .pickForParents:
            return "Pick for Parents"
        case .manageBatch:
            return "Select Photos"
        }
    }

    private var shouldShowFaceProgressBar: Bool {
        faceAnalysisStore != nil
            && store.canRunFaceAnalysis(photos: allPhotos)
            && facePhase != .idle
            && facePhase != .completed
    }

    var animationForTransitions: Animation? {
        reduceMotion ? .easeInOut(duration: 0.15) : .snappy(duration: 0.24)
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            VStack(spacing: 0) {
                if detail == nil, !isLoading, let errorMessage {
                    loadErrorView(message: errorMessage)
                } else {
                    if selectionMode == .none {
                        activityMetadataBar
                        Divider()
                    }

                    if !roster.isEmpty, selectionMode == .none {
                        rosterStripHeader
                        Divider()
                    }

                    if selectionMode == .none, let errorMessage {
                        inlineErrorBanner(message: errorMessage)
                        Divider()
                    }

                    if selectionMode == .none {
                        singleContextualStatusSlot
                    }

                    if isLoading && detail == nil {
                        ProgressView("Loading Activity…")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(CubbyTheme.groupedBackground)
                    } else if selectionMode == .pickForParents {
                        pickForParentsGroupedBody
                    } else if displayedPhotos.isEmpty && isImportingPhotos {
                        ProgressView(importingStatusText)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(CubbyTheme.groupedBackground)
                    } else if displayedPhotos.isEmpty {
                        emptyPhotosState
                    } else {
                        ScrollView {
                            LazyVGrid(columns: columns, spacing: 3) {
                                ForEach(Array(displayedPhotos.enumerated()), id: \.element.id) { index, photo in
                                    photoGridCell(photo, index: index, total: displayedPhotos.count)
                                }
                            }
                            .padding(.vertical, 3)
                        }
                        .background(CubbyTheme.groupedBackground)
                        .refreshable {
                            await loadDetail()
                        }
                    }

                    if selectionMode == .pickForParents {
                        parentAlbumBottomBar
                    } else if selectionMode == .manageBatch {
                        batchManageBottomBar
                    }
                }
            }

            if let toastMessage {
                floatingToastPill(message: toastMessage)
                    .padding(.bottom, selectionMode == .none ? 14 : 78)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                    .zIndex(20)
            }
        }
        .background(CubbyTheme.groupedBackground)
        .navigationTitle(navigationTitleText)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(selectionMode == .none ? .visible : .hidden, for: .tabBar)
        #endif
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                switch selectionMode {
                case .pickForParents:
                    Button("Done") {
                        CubbyTheme.triggerSelectionHaptic()
                        if !parentSelection.selectedPhotoIds.isEmpty && !hasSharedCurrentSelection {
                            isDiscardParentPicksDialogPresented = true
                        } else {
                            exitSelectionMode()
                        }
                    }
                    .font(.subheadline.weight(.semibold))
                    .accessibilityIdentifier("cubby.photos.pickForParentsToggle")

                case .manageBatch:
                    Button("Done") {
                        CubbyTheme.triggerSelectionHaptic()
                        exitSelectionMode()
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
                    .disabled(isImportingPhotos)
                    .accessibilityLabel("Import photos")
                    .accessibilityIdentifier("cubby.photos.activityImportButton")
                    #endif

                    Menu {
                        if !allPhotos.isEmpty {
                            let canPickAny = store.canPickForParents(photos: allPhotos)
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
                            isEditSheetPresented = true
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
        .task(id: "\(activitySummary.id)-\(store.refreshRevision)") {
            await loadDetail()
            if store.canRunFaceAnalysis(photos: allPhotos) {
                await faceAnalysisStore?.onActivityOpened(activityId: activitySummary.id)
            } else {
                _ = await faceAnalysisStore?.loadEvaluation(activityId: activitySummary.id)
            }
        }
        .onDisappear {
            toastDismissTask?.cancel()
        }
        .sheet(isPresented: $isRosterSheetPresented) {
            if let current = detail {
                ActivityRosterSheet(
                    detail: current,
                    store: store,
                    onUpdated: { updatedDetail in
                        detail = updatedDetail
                    }
                )
            }
        }
        .sheet(isPresented: $isEditSheetPresented) {
            EditPhotoActivitySheet(store: store, activity: activeActivity) { _ in
                Task { await loadDetail() }
            }
        }
        .cubbyFullScreenCover(item: $lightboxPresentation) { presentation in
            if let current = detail {
                ClassPhotoLightboxView(
                    presentation: presentation,
                    detail: current,
                    displayedPhotos: displayedPhotos,
                    store: store,
                    faceAnalysisStore: faceAnalysisStore,
                    onDetailMutated: {
                        await loadDetail()
                    },
                    onDismiss: {
                        lightboxPresentation = nil
                    }
                )
            }
        }
        .sheet(item: $moveRequest) { request in
            MovePhotoPickerSheet(
                photoCount: request.photoIds.count,
                activities: detail?.availableActivities ?? [],
                currentActivityId: activeActivity.id,
                onSelectDestination: { destId in
                    Task { await movePhotos(request.photoIds, to: destId) }
                }
            )
        }
        .confirmationDialog(
            deleteDialogTitle,
            isPresented: Binding(
                get: { deleteRequest != nil },
                set: { if !$0 { deleteRequest = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button(deleteButtonTitle, role: .destructive) {
                if let target = deleteRequest {
                    deleteRequest = nil
                    Task { await deletePhotos(target.photoIds) }
                }
            }
        } message: {
            Text(deleteDialogMessage)
        }
        .confirmationDialog(
            "Discard \(parentSelection.selectedPhotoIds.count) picked photo\(parentSelection.selectedPhotoIds.count == 1 ? "" : "s")?",
            isPresented: $isDiscardParentPicksDialogPresented,
            titleVisibility: .visible
        ) {
            Button("Discard Picks", role: .destructive) {
                exitSelectionMode()
            }
            Button("Keep Picking", role: .cancel) {}
        } message: {
            Text("You haven’t shared these picks for parents yet.")
        }
        .cubbyNativePhotoShareSheet(payload: $sharePayload) { completed in
            if completed {
                let count = parentSelection.selectedPhotoIds.count
                CubbyTheme.triggerSuccessHaptic()
                hasSharedCurrentSelection = true
                exitSelectionMode()
                showToast("Shared \(count) photo\(count == 1 ? "" : "s")")
            }
        }
    }

    // MARK: - Compact Activity Metadata Strip

    private var activityMetadataBar: some View {
        HStack(spacing: 8) {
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

                Text("\(allPhotos.count) photo\(allPhotos.count == 1 ? "" : "s")")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }
            .lineLimit(1)

            Spacer(minLength: 4)

            Button {
                CubbyTheme.triggerSelectionHaptic()
                isRosterSheetPresented = true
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
        if isImportingPhotos {
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                Text(importingStatusText)
                    .font(.caption.weight(.medium))
                Spacer()
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .background(CubbyTheme.emerald.opacity(0.10))
            .accessibilityIdentifier("cubby.photos.importingBanner")
            Divider()
        } else if shouldShowFaceProgressBar, let faceStore = faceAnalysisStore {
            ActivityFaceProgressBarView(
                phase: facePhase,
                onPause: {
                    Task { await faceStore.pauseAnalysis(activityId: activitySummary.id) }
                },
                onResume: {
                    Task { await faceStore.resumeAnalysis(activityId: activitySummary.id) }
                }
            )
            Divider()
        } else if !displayedPhotos.isEmpty,
                  (pendingFaceTotals.suggestions + pendingFaceTotals.reviews) > 0
        {
            ActivityFaceReviewLauncherBanner(
                suggestionCount: pendingFaceTotals.suggestions,
                reviewCount: pendingFaceTotals.reviews,
                onLaunchReview: {
                    lightboxPresentation = PhotoLightboxPresentation(mode: .reviewFaces)
                }
            )
        } else if displayedUntaggedCount > 0 {
            ActivityUntaggedReviewLauncherBanner(
                untaggedCount: displayedUntaggedCount,
                missingStudentCount: Int(activeActivity.missingCount),
                onLaunchReview: {
                    lightboxPresentation = PhotoLightboxPresentation(mode: .reviewUntagged)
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
                    errorMessage = nil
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
        let isManage = selectionMode == .manageBatch
        let isBatchSelected = batchSelectedPhotoIds.contains(photo.id)
        let isReportStarred = !photo.reportSelectedStudentIds.isEmpty
        let isCover = currentCoverPhotoId == photo.id
        let pendingCounts = !isManage
            ? PhotoLightboxSession.pendingCounts(
                for: photo,
                canRunFaceAnalysis: availability.canRunFaceAnalysis,
                suggestionsByPhoto: suggestionsByPhoto,
                reviewQueue: reviewQueue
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
                if batchSelectedPhotoIds.contains(photo.id) {
                    batchSelectedPhotoIds.remove(photo.id)
                } else {
                    batchSelectedPhotoIds.insert(photo.id)
                }
            } else {
                lightboxPresentation = PhotoLightboxPresentation(
                    mode: .browse(initialPhotoId: photo.id)
                )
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
                    Task { await setAsCover(photo) }
                } label: {
                    Label("Set as Cover", systemImage: "photo.artframe")
                }
                .disabled(!availability.canSetAsCover)

                Button {
                    moveRequest = MovePhotosRequest(photoIds: [photo.id])
                } label: {
                    Label("Move to Activity…", systemImage: "folder")
                }

                Button(role: .destructive) {
                    deleteRequest = DeletePhotosRequest(photoIds: [photo.id])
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
        let cov = parentCoverage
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
                                parentSelection.clearSelection()
                                hasSharedCurrentSelection = false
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
                    let urls = cov.shareFileURLs
                    guard !urls.isEmpty else { return }
                    CubbyTheme.triggerLightImpactHaptic()
                    sharePayload = ShareBatchPayload(urls: urls)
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
        let count = batchSelectedPhotoIds.count
        return VStack(spacing: 0) {
            Divider()
            HStack(spacing: 12) {
                Text("\(count) selected")
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()

                Spacer()

                Button {
                    moveRequest = MovePhotosRequest(photoIds: Array(batchSelectedPhotoIds))
                } label: {
                    Label("Move", systemImage: "folder")
                        .font(.subheadline.weight(.semibold))
                        .frame(minHeight: 34)
                }
                .buttonStyle(.bordered)
                .disabled(count == 0)

                Button(role: .destructive) {
                    deleteRequest = DeletePhotosRequest(photoIds: Array(batchSelectedPhotoIds))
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
                Task { await loadDetail() }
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

            if photoFilter == .all {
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
                .disabled(isImportingPhotos)
                .padding(.top, 4)
                #endif
            } else {
                Button("Show All Photos") {
                    CubbyTheme.triggerSelectionHaptic()
                    withAnimation(animationForTransitions) {
                        photoFilter = .all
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
        switch photoFilter {
        case .all:
            return "photo.badge.plus"
        case .untagged:
            return "checkmark.circle"
        case .student:
            return "person.crop.rectangle"
        }
    }

    private var emptyPhotosTitle: String {
        switch photoFilter {
        case .all:
            return "No Photos Yet"
        case .untagged:
            return "All Photos Tagged"
        case .student:
            return "No Photos Tagged with \(filteredStudent?.shortName ?? "Student")"
        }
    }

    private var emptyPhotosSubtitle: String {
        switch photoFilter {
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
                dismissToast()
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
        let count = deleteRequest?.photoIds.count ?? 1
        return count == 1 ? "Delete photo from Cubby?" : "Delete \(count) photos from Cubby?"
    }

    private var deleteButtonTitle: String {
        let count = deleteRequest?.photoIds.count ?? 1
        return count == 1 ? "Delete Photo" : "Delete \(count) Photos"
    }

    private var deleteDialogMessage: String {
        let count = deleteRequest?.photoIds.count ?? 1
        return count == 1
            ? "Removes this photo and any Photo Tags or Report selections from Cubby. Your original Photo Library copy stays untouched."
            : "Removes these photos and any Photo Tags or Report selections from Cubby. Your original Photo Library copies stay untouched."
    }

    func enterPickForParentsMode() {
        guard store.canPickForParents(photos: allPhotos) else { return }
        CubbyTheme.triggerSelectionHaptic()
        withAnimation(animationForTransitions) {
            photoFilter = .all
            untaggedHintStudentId = nil
            parentsUncoveredOnly = false
            hasSharedCurrentSelection = false
            parentSelection.begin()
            parentsRowOrder = parentSelection.initialRowStudentOrder(photos: allPhotos, roster: roster)
            selectionMode = .pickForParents
        }
    }

    private func enterManageBatchMode() {
        CubbyTheme.triggerSelectionHaptic()
        withAnimation(animationForTransitions) {
            photoFilter = .all
            untaggedHintStudentId = nil
            batchSelectedPhotoIds.removeAll()
            selectionMode = .manageBatch
        }
    }

    private func exitSelectionMode() {
        withAnimation(animationForTransitions) {
            parentSelection.end()
            parentsRowOrder = []
            parentsUncoveredOnly = false
            hasSharedCurrentSelection = false
            batchSelectedPhotoIds.removeAll()
            photoFilter = .all
            selectionMode = .none
        }
    }

    private func showToast(_ message: String) {
        toastDismissTask?.cancel()
        withAnimation(animationForTransitions) {
            toastMessage = message
        }
        #if canImport(UIKit)
        UIAccessibility.post(notification: .announcement, argument: message)
        #endif
        toastDismissTask = Task {
            try? await Task.sleep(for: .seconds(2.8))
            guard !Task.isCancelled else { return }
            withAnimation(animationForTransitions) {
                toastMessage = nil
            }
        }
    }

    private func dismissToast() {
        toastDismissTask?.cancel()
        withAnimation(animationForTransitions) {
            toastMessage = nil
        }
    }

    // MARK: - Actions

    private func loadDetail() async {
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = detail == nil
        errorMessage = nil
        do {
            let loaded = try await store.loadActivityDetail(activityId: activitySummary.id)
            guard generation == loadGeneration && !Task.isCancelled else { return }
            detail = loaded
            parentSelection.prune(validPhotos: loaded.photos)
            batchSelectedPhotoIds.formIntersection(Set(loaded.photos.map(\.id)))
            if loaded.activity.coverLocalPath == nil {
                currentCoverPhotoId = nil
            }
            if selectionMode == .pickForParents && parentsRowOrder.isEmpty {
                parentsRowOrder = parentSelection.initialRowStudentOrder(
                    photos: loaded.photos,
                    roster: loaded.roster
                )
            }
            isLoading = false
        } catch is CancellationError {
            if generation == loadGeneration {
                isLoading = false
            }
        } catch {
            guard generation == loadGeneration && !Task.isCancelled else { return }
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    #if canImport(PhotosUI)
    private func importPickedPhotos(_ items: [PhotosPickerItem]) async {
        errorMessage = nil
        dismissToast()
        importProgress = PhotoImportProgress(completed: 0, total: items.count)
        defer { importProgress = nil }
        do {
            let outcome = try await ClassroomPhotosPickerImporter.importItems(
                items,
                activityId: activitySummary.id,
                store: store,
                onProgress: { completed, total in
                    importProgress = PhotoImportProgress(completed: completed, total: total)
                }
            )
            if !outcome.imported.isEmpty {
                await loadDetail()
                CubbyTheme.triggerSuccessHaptic()
                if outcome.skippedDuplicateCount > 0 {
                    showToast(
                        "Imported \(outcome.imported.count) photo\(outcome.imported.count == 1 ? "" : "s") (\(outcome.skippedDuplicateCount) duplicate\(outcome.skippedDuplicateCount == 1 ? "" : "s") skipped)"
                    )
                } else {
                    showToast("Imported \(outcome.imported.count) photo\(outcome.imported.count == 1 ? "" : "s")")
                }
            } else if outcome.skippedDuplicateCount > 0 {
                showToast(
                    outcome.skippedDuplicateCount == 1
                        ? "Skipped 1 duplicate photo already in this Activity"
                        : "Skipped \(outcome.skippedDuplicateCount) duplicate photos already in this Activity"
                )
            } else {
                errorMessage = "Couldn’t import the selected photos."
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }
    #endif

    private func setAsCover(_ photo: MobileClassroomPhoto) async {
        errorMessage = nil
        do {
            _ = try await store.setActivityCover(activityId: activeActivity.id, fromPhotoId: photo.id)
            currentCoverPhotoId = photo.id
            CubbyTheme.triggerSuccessHaptic()
            showToast("Updated Activity cover")
            await loadDetail()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func movePhotos(_ photoIds: [String], to destinationActivityId: String?) async {
        guard !photoIds.isEmpty else { return }
        errorMessage = nil
        do {
            let result = try await store.movePhotos(photoIds: photoIds, toActivityId: destinationActivityId)
            if result.movedCount == 0 && result.skippedDuplicateCount > 0 {
                showToast(
                    photoIds.count == 1
                        ? "Photo is already in that Activity"
                        : "Selected photos are already in that Activity"
                )
                return
            }
            CubbyTheme.triggerSuccessHaptic()
            if selectionMode == .manageBatch {
                exitSelectionMode()
            }
            let moved = Int(result.movedCount)
            showToast(
                destinationActivityId == nil
                    ? "Moved \(moved) photo\(moved == 1 ? "" : "s") to Unassigned"
                    : "Moved \(moved) photo\(moved == 1 ? "" : "s")"
            )
            await loadDetail()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func deletePhotos(_ photoIds: [String]) async {
        guard !photoIds.isEmpty else { return }
        errorMessage = nil
        do {
            let deleted = Int(try await store.deletePhotos(photoIds: photoIds))
            CubbyTheme.triggerSuccessHaptic()
            if selectionMode == .manageBatch {
                exitSelectionMode()
            }
            showToast("Deleted \(deleted) photo\(deleted == 1 ? "" : "s")")
            await loadDetail()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
