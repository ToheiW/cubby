import CubbyClient
import Foundation
import Observation

/// `@Observable` `@MainActor` controller owning the full lifecycle, single-pass detail loading,
/// **Pick for Parents** selection, batch management, **Lightbox** navigation/face-review session,
/// and unified mutations for one **Photo Activity** (`ADR-0016`, `ADR-0019`, `ADR-0020`).
///
/// Centralizing orchestration here eliminates redundant double reloads between
/// `ClassPhotoActivityDetailView`'s `.task(id: store.refreshRevision)` and
/// `ClassPhotoLightboxView`'s `onDetailMutated` callbacks, while keeping both SwiftUI views thin
/// and declarative.
@Observable
public final class PhotoActivityController {
    public nonisolated enum SelectionMode: Equatable, Sendable {
        case none
        case pickForParents
        case manageBatch
    }

    public nonisolated struct PhotoImportProgress: Equatable, Sendable {
        public let completed: Int
        public let total: Int

        public init(completed: Int, total: Int) {
            self.completed = completed
            self.total = total
        }
    }

    public nonisolated struct MovePhotosRequest: Identifiable, Equatable, Sendable {
        public let id: UUID
        public let photoIds: [String]

        public init(id: UUID = UUID(), photoIds: [String]) {
            self.id = id
            self.photoIds = photoIds
        }
    }

    public nonisolated struct DeletePhotosRequest: Identifiable, Equatable, Sendable {
        public let id: UUID
        public let photoIds: [String]

        public init(id: UUID = UUID(), photoIds: [String]) {
            self.id = id
            self.photoIds = photoIds
        }
    }

    public nonisolated struct FourthPhotoConfirmRequest: Identifiable, Equatable, Sendable {
        public let id: UUID
        public let photoId: String
        public let studentId: String
        public let studentName: String
        public let currentCount: UInt32

        public init(
            id: UUID = UUID(),
            photoId: String,
            studentId: String,
            studentName: String,
            currentCount: UInt32
        ) {
            self.id = id
            self.photoId = photoId
            self.studentId = studentId
            self.studentName = studentName
            self.currentCount = currentCount
        }
    }

    public nonisolated enum ReportStarOutcome: Equatable, Sendable {
        case unselected
        case selected
        case needsFourthPhotoConfirmation
        case failed
    }

    public nonisolated enum MoveOutcome: Equatable, Sendable {
        case moved(count: Int, toUnassigned: Bool)
        case alreadyInDestination
        case failed
    }

    public let activityId: String
    public let initialActivitySummary: MobilePhotoActivitySummary
    public let store: ClassPhotosStore
    public let faceAnalysisStore: FaceAnalysisStore?

    // Detail & loading state
    public private(set) var detail: PhotoActivityDetailView?
    public private(set) var isLoading = false
    public private(set) var isMutating = false
    public var errorMessage: String?
    public private(set) var currentCoverPhotoId: String?
    public private(set) var importProgress: PhotoImportProgress?
    /// Total number of `photoActivityDetail` loads completed (exposed for single-pass reload verification).
    public private(set) var detailLoadCount = 0

    // Filter & inline roster hint state
    public var photoFilter: ActivityPhotoFilter = .all
    public var untaggedHintStudentId: String?

    // Selection modes
    public private(set) var selectionMode: SelectionMode = .none
    public var parentSelection = ParentAlbumSelection()
    public var parentsRowOrder: [String] = []
    public var parentsUncoveredOnly = false
    public private(set) var hasSharedCurrentSelection = false
    public var isDiscardParentPicksDialogPresented = false
    public var batchSelectedPhotoIds: Set<String> = []

    // Sheets, dialogs & toasts
    var sharePayload: ShareBatchPayload?
    public var isRosterSheetPresented = false
    public var isEditSheetPresented = false
    public var moveRequest: MovePhotosRequest?
    public var deleteRequest: DeletePhotosRequest?
    public var toastMessage: String?

    // Lightbox presentation & session state
    public var lightboxPresentation: PhotoLightboxPresentation?
    public var lightboxSession: PhotoLightboxSession?
    public var isCurrentPhotoZoomed = false
    public var isLightboxTagsSheetPresented = false
    public var isLightboxMoveSheetPresented = false
    public var isLightboxConfirmingDelete = false
    public var pendingFourthConfirm: FourthPhotoConfirmRequest?
    public var notListedReviewItem: MobileActivityReviewQueueItem?
    public var lightboxErrorMessage: String?
    public var lightboxStatusToast: String?

    private var loadGeneration: UInt64 = 0
    private var lastSeenStoreRevision: UInt64
    private var inFlightMutationDepth = 0
    private var hasCompletedInitialAppear = false
    private var toastDismissTask: Task<Void, Never>?
    private var lightboxToastDismissTask: Task<Void, Never>?

    public init(
        activitySummary: MobilePhotoActivitySummary,
        store: ClassPhotosStore,
        faceAnalysisStore: FaceAnalysisStore? = nil
    ) {
        self.activityId = activitySummary.id
        self.initialActivitySummary = activitySummary
        self.store = store
        self.faceAnalysisStore = faceAnalysisStore
        self.lastSeenStoreRevision = store.refreshRevision
    }

    // MARK: - Derived Read Models

    public var activeActivity: MobilePhotoActivitySummary {
        detail?.activity ?? initialActivitySummary
    }

    public var allPhotos: [MobileClassroomPhoto] {
        detail?.photos ?? []
    }

    public var roster: [MobileActivityRosterStudent] {
        detail?.roster ?? []
    }

    public var photosById: [String: MobileClassroomPhoto] {
        Dictionary(uniqueKeysWithValues: allPhotos.map { ($0.id, $0) })
    }

    public var displayedPhotos: [MobileClassroomPhoto] {
        photoFilter.apply(to: allPhotos)
    }

    public var untaggedPhotoCount: Int {
        allPhotos.reduce(0) { $0 + ($1.tags.isEmpty ? 1 : 0) }
    }

    public var displayedUntaggedCount: Int {
        displayedPhotos.reduce(0) { $0 + ($1.tags.isEmpty ? 1 : 0) }
    }

    public var filteredStudent: MobileActivityRosterStudent? {
        guard let filterStudentId = photoFilter.studentId else { return nil }
        return roster.first(where: { $0.studentId == filterStudentId })
    }

    public var untaggedHintStudent: MobileActivityRosterStudent? {
        guard let untaggedHintStudentId else { return nil }
        return roster.first(where: { $0.studentId == untaggedHintStudentId })
    }

    public var parentCoverage: ParentAlbumCoverageSummary {
        parentSelection.coverage(photos: allPhotos, roster: roster)
    }

    public var parentGroupedRows: ParentAlbumGroupedRows {
        parentSelection.groupedRows(
            photos: allPhotos,
            roster: roster,
            rowOrder: parentsRowOrder,
            uncoveredOnly: parentsUncoveredOnly
        )
    }

    public var facePhase: FaceAnalysisPhase {
        faceAnalysisStore?.phase(for: activityId) ?? .idle
    }

    public var suggestionsByPhoto: [String: [MobileActivityFaceSuggestion]] {
        faceAnalysisStore?.suggestionsByPhoto(for: activityId) ?? [:]
    }

    public var reviewQueue: [MobileActivityReviewQueueItem] {
        faceAnalysisStore?.reviewQueue(for: activityId) ?? []
    }

    public var pendingFaceTotals: (suggestions: Int, reviews: Int) {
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

    public var totalPendingFacesCount: Int {
        let totals = pendingFaceTotals
        return totals.suggestions + totals.reviews
    }

    public var shouldShowFaceProgressBar: Bool {
        faceAnalysisStore != nil
            && store.canRunFaceAnalysis(photos: allPhotos)
            && facePhase != .idle
            && facePhase != .completed
    }

    public var isImportingPhotos: Bool {
        importProgress != nil || store.isImporting
    }

    public var importingStatusText: String {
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

    // MARK: - Lightbox Derived Read Models

    public var orderedLightboxPhotos: [MobileClassroomPhoto] {
        guard let lightboxSession else { return [] }
        let lookup = photosById
        return lightboxSession.photoIds.compactMap { lookup[$0] }
    }

    public var currentLightboxPhoto: MobileClassroomPhoto? {
        guard let lightboxSession else { return nil }
        let lookup = photosById
        if let id = lightboxSession.currentPhotoId, let photo = lookup[id] {
            return photo
        }
        return orderedLightboxPhotos.first
    }

    public var currentLightboxPhotoIndex: Int? {
        guard let currentLightboxPhoto else { return nil }
        return orderedLightboxPhotos.firstIndex(where: { $0.id == currentLightboxPhoto.id })
    }

    public func faceBoxes(for photo: MobileClassroomPhoto) -> [InteractiveFaceBoxItem] {
        PhotoLightboxSession.faceBoxes(
            for: photo,
            canRunFaceAnalysis: store.actionAvailability(for: photo).canRunFaceAnalysis,
            suggestions: suggestionsByPhoto[photo.id] ?? [],
            reviews: reviewQueue.filter { $0.photoId == photo.id }
        )
    }

    public var currentLightboxPhotoBoxes: [InteractiveFaceBoxItem] {
        guard let currentLightboxPhoto else { return [] }
        return faceBoxes(for: currentLightboxPhoto)
    }

    public var selectedFaceBox: InteractiveFaceBoxItem? {
        guard let selectedId = lightboxSession?.selectedFaceBoxId else { return nil }
        return currentLightboxPhotoBoxes.first(where: { $0.id == selectedId })
    }

    public func nextPendingPhoto(excluding photoId: String?) -> MobileClassroomPhoto? {
        let sessionIds = lightboxSession?.photoIds ?? []
        let candidates = orderedLightboxPhotos + displayedPhotos.filter { p in
            !sessionIds.contains(p.id)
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

    // MARK: - Lifecycle & Single-Pass Detail Loading

    /// Loads detail once and triggers on-demand face evaluation / CoreML analysis for the Activity.
    public func onAppear() async {
        await loadDetail()
        hasCompletedInitialAppear = true
        if store.refreshRevision != lastSeenStoreRevision {
            await loadDetail()
        }
        if store.canRunFaceAnalysis(photos: allPhotos) {
            await faceAnalysisStore?.onActivityOpened(activityId: activityId)
        } else {
            _ = await faceAnalysisStore?.loadEvaluation(activityId: activityId)
        }
    }

    /// Loads `PhotoActivityDetailView` once with generation-counter protection against stale races.
    public func loadDetail() async {
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = detail == nil
        errorMessage = nil
        let revisionAtStart = store.refreshRevision
        lastSeenStoreRevision = revisionAtStart

        do {
            let loaded = try await store.loadActivityDetail(activityId: activityId)
            guard generation == loadGeneration && !Task.isCancelled else { return }
            lastSeenStoreRevision = revisionAtStart
            detailLoadCount += 1
            applyLoadedDetail(loaded)
            isLoading = false
        } catch is CancellationError {
            if generation == loadGeneration {
                isLoading = false
            }
        } catch {
            guard generation == loadGeneration && !Task.isCancelled else { return }
            lastSeenStoreRevision = revisionAtStart
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    /// Reloads detail ONLY when `store.refreshRevision` changed externally (e.g. LAN sync or
    /// Unassigned photo filing) — skips revisions bumped by this controller's own mutations or
    /// an active photo import.
    public func handleStoreRevisionChanged(_ newRevision: UInt64) async {
        guard hasCompletedInitialAppear else { return }
        guard inFlightMutationDepth == 0, !isImportingPhotos else { return }
        guard newRevision != lastSeenStoreRevision else { return }
        await loadDetail()
    }

    /// Applies an already-returned `PhotoActivityDetailView` (e.g. from `ActivityRosterSheet`)
    /// without issuing a redundant network/FFI fetch.
    public func applyUpdatedDetail(_ updated: PhotoActivityDetailView) {
        lastSeenStoreRevision = store.refreshRevision
        applyLoadedDetail(updated)
    }

    public func cancelTransientTasks() {
        toastDismissTask?.cancel()
        toastDismissTask = nil
        lightboxToastDismissTask?.cancel()
        lightboxToastDismissTask = nil
    }

    // MARK: - Selection Modes & Toasts

    public func enterPickForParentsMode() -> Bool {
        guard store.canPickForParents(photos: allPhotos) else { return false }
        photoFilter = .all
        untaggedHintStudentId = nil
        parentsUncoveredOnly = false
        hasSharedCurrentSelection = false
        parentSelection.begin()
        parentsRowOrder = parentSelection.initialRowStudentOrder(photos: allPhotos, roster: roster)
        selectionMode = .pickForParents
        return true
    }

    public func enterManageBatchMode() {
        photoFilter = .all
        untaggedHintStudentId = nil
        batchSelectedPhotoIds.removeAll()
        selectionMode = .manageBatch
    }

    public func exitSelectionMode() {
        parentSelection.end()
        parentsRowOrder = []
        parentsUncoveredOnly = false
        hasSharedCurrentSelection = false
        batchSelectedPhotoIds.removeAll()
        photoFilter = .all
        selectionMode = .none
    }

    public func toggleParentPhoto(_ photo: MobileClassroomPhoto) {
        guard store.actionAvailability(for: photo).canPickForParents else { return }
        parentSelection.toggle(photo: photo)
        hasSharedCurrentSelection = false
    }

    public func clearParentSelection() {
        parentSelection.clearSelection()
        hasSharedCurrentSelection = false
    }

    public func handleParentShareCompleted() {
        let count = parentSelection.selectedPhotoIds.count
        hasSharedCurrentSelection = true
        exitSelectionMode()
        showToast("Shared \(count) photo\(count == 1 ? "" : "s")")
    }

    public func prepareParentSharePayload() -> Bool {
        let urls = parentCoverage.shareFileURLs
        guard !urls.isEmpty else { return false }
        sharePayload = ShareBatchPayload(urls: urls)
        return true
    }

    public func toggleBatchSelection(photoId: String) {
        if batchSelectedPhotoIds.contains(photoId) {
            batchSelectedPhotoIds.remove(photoId)
        } else {
            batchSelectedPhotoIds.insert(photoId)
        }
    }

    public func setImportProgress(_ progress: PhotoImportProgress?) {
        let wasImporting = importProgress != nil
        importProgress = progress
        if wasImporting,
           progress == nil,
           hasCompletedInitialAppear,
           inFlightMutationDepth == 0,
           !store.isImporting,
           store.refreshRevision != lastSeenStoreRevision
        {
            Task { [weak self] in
                await self?.reloadIfStoreRevisionAdvanced()
            }
        }
    }

    public func showToast(_ message: String) {
        toastDismissTask?.cancel()
        toastMessage = message
        toastDismissTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.8))
            guard !Task.isCancelled else { return }
            self?.toastMessage = nil
        }
    }

    public func dismissToast() {
        toastDismissTask?.cancel()
        toastDismissTask = nil
        toastMessage = nil
    }

    public func showLightboxToast(_ message: String) {
        lightboxToastDismissTask?.cancel()
        lightboxStatusToast = message
        lightboxToastDismissTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.8))
            guard !Task.isCancelled else { return }
            if self?.lightboxStatusToast == message {
                self?.lightboxStatusToast = nil
            }
        }
    }

    public func dismissLightboxToast() {
        lightboxToastDismissTask?.cancel()
        lightboxToastDismissTask = nil
        lightboxStatusToast = nil
    }

    // MARK: - Lightbox Presentation & Navigation

    public func openLightbox(mode: PhotoLightboxPresentation.Mode) {
        guard detail != nil else { return }
        let currentDisplayed = displayedPhotos
        let currentSuggestions = suggestionsByPhoto
        let currentReviews = reviewQueue
        let photoIds = PhotoLightboxSession.initialPhotoIds(
            mode: mode,
            displayedPhotos: currentDisplayed,
            canAnalyzePhoto: { [store] in store.actionAvailability(for: $0).canRunFaceAnalysis },
            suggestionsByPhoto: currentSuggestions,
            reviewQueue: currentReviews
        )

        let initialId: String? = switch mode {
        case .browse(let id):
            photoIds.contains(id) ? id : photoIds.first
        case .reviewFaces, .reviewUntagged:
            photoIds.first
        }

        let initialBoxes: [InteractiveFaceBoxItem]
        if let initialId, let photo = photosById[initialId] {
            initialBoxes = faceBoxes(for: photo)
        } else {
            initialBoxes = []
        }

        isCurrentPhotoZoomed = false
        lightboxErrorMessage = nil
        dismissLightboxToast()
        isLightboxTagsSheetPresented = false
        isLightboxMoveSheetPresented = false
        isLightboxConfirmingDelete = false
        pendingFourthConfirm = nil
        notListedReviewItem = nil

        lightboxSession = PhotoLightboxSession(
            mode: mode,
            photoIds: photoIds,
            initialPhotoId: initialId,
            initialBoxes: initialBoxes
        )
        lightboxPresentation = PhotoLightboxPresentation(mode: mode)
    }

    public func dismissLightbox() {
        dismissLightboxToast()
        lightboxPresentation = nil
        lightboxSession = nil
        isCurrentPhotoZoomed = false
        isLightboxTagsSheetPresented = false
        isLightboxMoveSheetPresented = false
        isLightboxConfirmingDelete = false
        pendingFourthConfirm = nil
        notListedReviewItem = nil
        lightboxErrorMessage = nil
    }

    public func selectLightboxPhoto(_ photoId: String) {
        guard var session = lightboxSession, photoId != session.currentPhotoId else { return }
        isCurrentPhotoZoomed = false
        let nextBoxes = photosById[photoId].map(faceBoxes(for:)) ?? []
        session.selectPhoto(photoId, boxes: nextBoxes)
        lightboxSession = session
    }

    public func selectLightboxFaceBox(_ boxId: String?) {
        guard var session = lightboxSession else { return }
        session.selectFaceBox(boxId)
        lightboxSession = session
    }

    public func toggleLightboxFocusOnFace() {
        guard var session = lightboxSession else { return }
        session.isFocusedOnFace.toggle()
        lightboxSession = session
    }

    public func cycleLightboxFace(step: Int) {
        guard var session = lightboxSession else { return }
        session.cycleFace(step: step, boxes: currentLightboxPhotoBoxes)
        lightboxSession = session
    }

    public func handleLightboxEmptyTap() {
        guard var session = lightboxSession else { return }
        session.handleEmptyPhotoTap()
        lightboxSession = session
    }

    public func handleLightboxZoomChanged(_ zoomed: Bool) {
        isCurrentPhotoZoomed = zoomed
        if !zoomed, var session = lightboxSession, session.isFocusedOnFace {
            session.isFocusedOnFace = false
            lightboxSession = session
        }
    }

    public func jumpToNextPendingPhoto() {
        guard let current = currentLightboxPhoto,
              let nextPending = nextPendingPhoto(excluding: current.id),
              var session = lightboxSession
        else {
            return
        }
        isCurrentPhotoZoomed = false
        if !session.photoIds.contains(nextPending.id) {
            session.photoIds.append(nextPending.id)
        }
        session.selectPhoto(nextPending.id, boxes: faceBoxes(for: nextPending))
        lightboxSession = session
    }

    public func prepareCurrentPhotoSharePayload() {
        guard let path = currentLightboxPhoto?.localFilePath else { return }
        isLightboxTagsSheetPresented = false
        sharePayload = ShareBatchPayload(urls: [URL(fileURLWithPath: path)])
    }

    public func advanceAfterFaceMutation(on photoId: String) {
        guard var session = lightboxSession else { return }
        let updatedBoxes = photosById[photoId].map(faceBoxes(for:)) ?? []
        let nextPhoto = nextPendingPhoto(excluding: photoId)
        let nextBoxes = nextPhoto.map(faceBoxes(for:)) ?? []
        if nextPhoto?.id != photoId {
            isCurrentPhotoZoomed = false
        }
        session.advanceAfterResolvingFace(
            currentPhotoBoxes: updatedBoxes,
            nextPendingPhotoId: nextPhoto?.id,
            nextPendingPhotoBoxes: nextBoxes
        )
        lightboxSession = session
    }

    // MARK: - Unified Face Review Mutations (Single-Pass Refresh)

    @discardableResult
    public func acceptSuggestion(_ suggestion: MobileActivityFaceSuggestion) async -> Bool {
        guard let faceAnalysisStore else { return false }
        return await performLightboxMutation(onFacePhotoId: suggestion.photoId) {
            _ = try await faceAnalysisStore.acceptSuggestion(
                suggestion,
                activityId: activityId
            )
        }
    }

    @discardableResult
    public func rejectSuggestion(_ suggestion: MobileActivityFaceSuggestion) async -> Bool {
        guard let faceAnalysisStore else { return false }
        return await performLightboxMutation(onFacePhotoId: suggestion.photoId) {
            try await faceAnalysisStore.rejectSuggestion(
                suggestion,
                activityId: activityId
            )
        }
    }

    @discardableResult
    public func acceptReviewCandidate(
        _ item: MobileActivityReviewQueueItem,
        studentId: String
    ) async -> Bool {
        guard let faceAnalysisStore else { return false }
        return await performLightboxMutation(onFacePhotoId: item.photoId) {
            _ = try await faceAnalysisStore.acceptReviewCandidate(
                item,
                studentId: studentId,
                activityId: activityId
            )
        }
    }

    @discardableResult
    public func resolveNotListed(
        _ item: MobileActivityReviewQueueItem,
        pickedStudentId: String?
    ) async -> Bool {
        guard let faceAnalysisStore else { return false }
        return await performLightboxMutation(onFacePhotoId: item.photoId) {
            try await faceAnalysisStore.resolveReviewNotListed(
                item,
                pickedStudentId: pickedStudentId,
                activityId: activityId
            )
        }
    }

    /// Dismisses a face box directly via `FaceAnalysisStore.dismissFaceBox` without synthesizing
    /// a dummy `MobileActivityReviewQueueItem`.
    @discardableResult
    public func dismissFaceBox(
        photoId: String,
        faceBox: MobileNormalizedFaceBox
    ) async -> Bool {
        guard let faceAnalysisStore else { return false }
        return await performLightboxMutation(onFacePhotoId: photoId) {
            try await faceAnalysisStore.dismissFaceBox(
                photoId: photoId,
                faceBox: faceBox,
                activityId: activityId
            )
        }
    }

    // MARK: - Unified Photo, Tag, Report & Cover Mutations (Single-Pass Refresh)

    @discardableResult
    public func toggleManualTag(
        photo: MobileClassroomPhoto,
        student: MobileActivityRosterStudent,
        currentlyTagged: Bool
    ) async -> Bool {
        await withMutationScope {
            isMutating = true
            lightboxErrorMessage = nil
            defer { isMutating = false }
            do {
                _ = try await store.setPhotoTag(
                    photoId: photo.id,
                    studentId: student.studentId,
                    tagged: !currentlyTagged
                )
                await loadDetail()
                return true
            } catch {
                lightboxErrorMessage = error.localizedDescription
                return false
            }
        }
    }

    @discardableResult
    public func toggleReportStar(
        photo: MobileClassroomPhoto,
        student: MobileActivityRosterStudent,
        currentlyStarred: Bool
    ) async -> ReportStarOutcome {
        await withMutationScope {
            isMutating = true
            lightboxErrorMessage = nil
            defer { isMutating = false }
            do {
                if currentlyStarred {
                    _ = try await store.deselectPhotoForReport(
                        studentId: student.studentId,
                        photoId: photo.id
                    )
                    await loadDetail()
                    return .unselected
                } else {
                    let outcome = try await store.selectPhotoForReport(
                        studentId: student.studentId,
                        photoId: photo.id,
                        confirmFourthPhoto: false
                    )
                    switch outcome {
                    case .selected, .alreadySelected:
                        await loadDetail()
                        return .selected
                    case .needsFourthPhotoConfirmation(_, let currentCount):
                        lastSeenStoreRevision = store.refreshRevision
                        pendingFourthConfirm = FourthPhotoConfirmRequest(
                            photoId: photo.id,
                            studentId: student.studentId,
                            studentName: student.shortName,
                            currentCount: currentCount
                        )
                        return .needsFourthPhotoConfirmation
                    }
                }
            } catch {
                lightboxErrorMessage = error.localizedDescription
                return .failed
            }
        }
    }

    @discardableResult
    public func confirmFourthReportPhoto(
        photoId: String,
        studentId: String
    ) async -> Bool {
        await withMutationScope {
            isMutating = true
            lightboxErrorMessage = nil
            defer { isMutating = false }
            do {
                _ = try await store.selectPhotoForReport(
                    studentId: studentId,
                    photoId: photoId,
                    confirmFourthPhoto: true
                )
                pendingFourthConfirm = nil
                await loadDetail()
                return true
            } catch {
                lightboxErrorMessage = error.localizedDescription
                return false
            }
        }
    }

    @discardableResult
    public func setAsCover(
        _ photo: MobileClassroomPhoto,
        fromLightbox: Bool = false
    ) async -> Bool {
        await withMutationScope {
            if fromLightbox {
                isMutating = true
                lightboxErrorMessage = nil
            } else {
                errorMessage = nil
            }
            defer {
                if fromLightbox { isMutating = false }
            }
            do {
                _ = try await store.setActivityCover(activityId: activeActivity.id, fromPhotoId: photo.id)
                currentCoverPhotoId = photo.id
                await loadDetail()
                if fromLightbox {
                    showLightboxToast("Set as Activity cover")
                } else {
                    showToast("Updated Activity cover")
                }
                return true
            } catch {
                if fromLightbox {
                    lightboxErrorMessage = error.localizedDescription
                } else {
                    errorMessage = error.localizedDescription
                }
                return false
            }
        }
    }

    @discardableResult
    public func movePhotos(
        _ photoIds: [String],
        to destinationActivityId: String?,
        fromLightbox: Bool = false
    ) async -> MoveOutcome {
        guard !photoIds.isEmpty else { return .failed }
        return await withMutationScope {
            if fromLightbox {
                isMutating = true
                lightboxErrorMessage = nil
            } else {
                errorMessage = nil
            }
            defer {
                if fromLightbox { isMutating = false }
            }
            do {
                let result = try await store.movePhotos(
                    photoIds: photoIds,
                    toActivityId: destinationActivityId
                )
                if result.movedCount == 0 && result.skippedDuplicateCount > 0 {
                    lastSeenStoreRevision = store.refreshRevision
                    if fromLightbox {
                        showLightboxToast("Photo is already in that Activity")
                    } else {
                        showToast(
                            photoIds.count == 1
                                ? "Photo is already in that Activity"
                                : "Selected photos are already in that Activity"
                        )
                    }
                    return .alreadyInDestination
                }
                if !fromLightbox && selectionMode == .manageBatch {
                    exitSelectionMode()
                }
                await loadDetail()
                if fromLightbox {
                    removePhotosFromLightbox(photoIds)
                } else {
                    let moved = Int(result.movedCount)
                    showToast(
                        destinationActivityId == nil
                            ? "Moved \(moved) photo\(moved == 1 ? "" : "s") to Unassigned"
                            : "Moved \(moved) photo\(moved == 1 ? "" : "s")"
                    )
                }
                return .moved(count: Int(result.movedCount), toUnassigned: destinationActivityId == nil)
            } catch {
                if fromLightbox {
                    lightboxErrorMessage = error.localizedDescription
                } else {
                    errorMessage = error.localizedDescription
                }
                return .failed
            }
        }
    }

    @discardableResult
    public func deletePhotos(
        _ photoIds: [String],
        fromLightbox: Bool = false
    ) async -> Int? {
        guard !photoIds.isEmpty else { return nil }
        return await withMutationScope {
            if fromLightbox {
                isMutating = true
                lightboxErrorMessage = nil
            } else {
                errorMessage = nil
            }
            defer {
                if fromLightbox { isMutating = false }
            }
            do {
                let deleted = Int(try await store.deletePhotos(photoIds: photoIds))
                if !fromLightbox && selectionMode == .manageBatch {
                    exitSelectionMode()
                }
                await loadDetail()
                if fromLightbox {
                    removePhotosFromLightbox(photoIds)
                } else {
                    showToast("Deleted \(deleted) photo\(deleted == 1 ? "" : "s")")
                }
                return deleted
            } catch {
                if fromLightbox {
                    lightboxErrorMessage = error.localizedDescription
                } else {
                    errorMessage = error.localizedDescription
                }
                return nil
            }
        }
    }

    /// Runs a single-pass detail reload after a completed photo import without double reloading
    /// on the `store.refreshRevision` bump caused by `importStagedPhotoFiles`.
    public func finishImport(importedCount: Int, skippedDuplicateCount: Int) async {
        await withMutationScope {
            if importedCount > 0 {
                await loadDetail()
                if skippedDuplicateCount > 0 {
                    showToast(
                        "Imported \(importedCount) photo\(importedCount == 1 ? "" : "s") (\(skippedDuplicateCount) duplicate\(skippedDuplicateCount == 1 ? "" : "s") skipped)"
                    )
                } else {
                    showToast("Imported \(importedCount) photo\(importedCount == 1 ? "" : "s")")
                }
            } else if skippedDuplicateCount > 0 {
                lastSeenStoreRevision = store.refreshRevision
                showToast(
                    skippedDuplicateCount == 1
                        ? "Skipped 1 duplicate photo already in this Activity"
                        : "Skipped \(skippedDuplicateCount) duplicate photos already in this Activity"
                )
            } else {
                lastSeenStoreRevision = store.refreshRevision
                errorMessage = "Couldn’t import the selected photos."
            }
        }
    }

    // MARK: - Private Helpers

    private func withMutationScope<T>(_ body: () async -> T) async -> T {
        inFlightMutationDepth += 1
        let result = await body()
        inFlightMutationDepth -= 1
        await reloadIfStoreRevisionAdvanced()
        return result
    }

    private func reloadIfStoreRevisionAdvanced() async {
        guard hasCompletedInitialAppear,
              inFlightMutationDepth == 0,
              !isImportingPhotos,
              store.refreshRevision != lastSeenStoreRevision
        else {
            return
        }
        await loadDetail()
    }

    private func applyLoadedDetail(_ loaded: PhotoActivityDetailView) {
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
    }

    private func performLightboxMutation(
        onFacePhotoId photoId: String,
        _ operation: () async throws -> Void
    ) async -> Bool {
        await withMutationScope {
            isMutating = true
            lightboxErrorMessage = nil
            defer { isMutating = false }
            do {
                try await operation()
                await loadDetail()
                advanceAfterFaceMutation(on: photoId)
                return true
            } catch {
                lightboxErrorMessage = error.localizedDescription
                return false
            }
        }
    }

    private func removePhotosFromLightbox(_ photoIds: [String]) {
        guard var session = lightboxSession else { return }
        let lookup = photosById
        var hasRemaining = true
        for id in photoIds {
            hasRemaining = session.handlePhotoRemoved(removedId: id) { remainingId in
                lookup[remainingId].map(faceBoxes(for:)) ?? []
            }
        }
        if hasRemaining {
            lightboxSession = session
        } else {
            dismissLightbox()
        }
    }
}
