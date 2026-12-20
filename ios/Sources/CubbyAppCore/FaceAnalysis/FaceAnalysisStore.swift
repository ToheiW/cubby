import CubbyClient
import CubbyFaceCoreML
import Foundation
import Observation
import os

/// Per-Activity `@MainActor` face matching UI state derived from `FaceCache` & background CoreML.
public struct ActivityFaceAnalysisState: Equatable, Sendable {
    public var evaluation: MobileActivityFaceEvaluation?
    public var phase: FaceAnalysisPhase = .idle
    public var isReviewBannerExpanded: Bool = true
    public var errorMessage: String?

    public init(
        evaluation: MobileActivityFaceEvaluation? = nil,
        phase: FaceAnalysisPhase = .idle,
        isReviewBannerExpanded: Bool = true,
        errorMessage: String? = nil
    ) {
        self.evaluation = evaluation
        self.phase = phase
        self.isReviewBannerExpanded = isReviewBannerExpanded
        self.errorMessage = errorMessage
    }
}

/// `@Observable` `@MainActor` coordinator bridging `BackgroundFaceAnalysisRunner` (`CubbyFaceCoreML`)
/// and device-local `FaceCache` with iPhone's `Class → Photos → Activity` UI (`ADR-0019`, Ticket 07).
///
/// - Never triggers an eager full-Vault scan on app launch.
/// - Strictly gates analysis on ≥ 1 opted-in rostered student with ≥ 1 reference.
/// - Triggers automatically ONLY after local photo import or when opening an Activity with
///   unanalysed photos.
/// - Observes `DevicePowerThermalMonitor` to auto-pause under Low Power Mode / `.serious` thermal.
@Observable
public final class FaceAnalysisStore {
    public private(set) var statesByActivityId: [String: ActivityFaceAnalysisState] = [:]
    public private(set) var lastReconcileResult: MobileFaceCacheReconcileResult?
    public private(set) var latestPowerThermalSnapshot: DevicePowerThermalSnapshot

    public var onVaultDidMutate: (@MainActor () -> Void)?

    private var client: CubbyClient
    private let runner: BackgroundFaceAnalysisRunner
    private let powerThermalMonitor: any DevicePowerThermalMonitor
    private var monitorTask: Task<Void, Never>?

    public var activeModelId: String {
        runner.modelId
    }

    public init(
        client: CubbyClient,
        inference: any FaceInferenceExecutor = LiveCoreMLFaceInferenceExecutor(),
        powerThermalMonitor: any DevicePowerThermalMonitor = LiveProcessInfoPowerThermalMonitor(),
        uiThrottleInterval: Duration = .milliseconds(250),
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.runner = BackgroundFaceAnalysisRunner(
            inference: inference,
            powerThermalMonitor: powerThermalMonitor,
            uiThrottleInterval: uiThrottleInterval
        )
        self.powerThermalMonitor = powerThermalMonitor
        self.latestPowerThermalSnapshot = powerThermalMonitor.currentSnapshot()
        self.onVaultDidMutate = onVaultDidMutate
        startPowerThermalObservation()
    }

    private var clientGeneration: UInt64 = 0

    public func attachClient(_ newClient: CubbyClient) {
        clientGeneration &+= 1
        self.client = newClient
        statesByActivityId.removeAll()
        lastReconcileResult = nil
        Task { [runner] in
            await runner.cancelAll()
        }
    }

    public func stopObserving() {
        monitorTask?.cancel()
        monitorTask = nil
    }

    // MARK: - Read Helpers for Views

    public func state(for activityId: String) -> ActivityFaceAnalysisState {
        statesByActivityId[activityId] ?? ActivityFaceAnalysisState()
    }

    public func evaluation(for activityId: String) -> MobileActivityFaceEvaluation? {
        statesByActivityId[activityId]?.evaluation
    }

    public func phase(for activityId: String) -> FaceAnalysisPhase {
        statesByActivityId[activityId]?.phase ?? .idle
    }

    public func suggestionsByPhoto(for activityId: String) -> [String: [MobileActivityFaceSuggestion]] {
        guard let suggestions = statesByActivityId[activityId]?.evaluation?.suggestions else {
            return [:]
        }
        return Dictionary(grouping: suggestions, by: \.photoId)
    }

    public func reviewQueue(for activityId: String) -> [MobileActivityReviewQueueItem] {
        statesByActivityId[activityId]?.evaluation?.reviewQueue ?? []
    }

    public func isReviewBannerExpanded(for activityId: String) -> Bool {
        statesByActivityId[activityId]?.isReviewBannerExpanded ?? true
    }

    public func toggleReviewBannerExpanded(for activityId: String) {
        var current = statesByActivityId[activityId] ?? ActivityFaceAnalysisState()
        current.isReviewBannerExpanded.toggle()
        statesByActivityId[activityId] = current
    }

    // MARK: - On-Demand Analysis Lifecycle

    /// Loads current `FaceCache` suggestions, review queue, and derived job progress for `activityId`
    /// without starting CoreML inference.
    @discardableResult
    public func loadEvaluation(activityId: String) async -> MobileActivityFaceEvaluation? {
        let generation = clientGeneration
        let activeClient = client
        do {
            let eval = try await activeClient.activityFaceEvaluation(
                activityId: activityId,
                activeModelId: activeModelId
            )
            guard generation == clientGeneration else { return nil }
            applyLoadedEvaluation(eval, for: activityId)
            return eval
        } catch {
            guard generation == clientGeneration else { return nil }
            CubbyLog.ui.error(
                "Failed loading face evaluation activityId=\(activityId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            var current = statesByActivityId[activityId] ?? ActivityFaceAnalysisState()
            current.errorMessage = error.localizedDescription
            statesByActivityId[activityId] = current
            return nil
        }
    }

    /// Invoked when opening an Activity: loads current suggestions/review queue and starts
    /// off-`MainActor` analysis ONLY when `isAnalysisEligible == true`, unanalysed photos exist,
    /// and the job is not explicitly paused.
    public func onActivityOpened(activityId: String) async {
        let generation = clientGeneration
        guard let eval = await loadEvaluation(activityId: activityId) else { return }
        guard generation == clientGeneration else { return }
        guard eval.isAnalysisEligible else { return }
        guard eval.jobProgress.pendingPhotos > 0 else { return }
        if eval.jobProgress.job?.status == .paused {
            return
        }
        await startAnalysis(activityId: activityId, userOverrideAutoPause: false)
    }

    /// Invoked automatically after local photo import into an Activity (never for Unassigned `nil`).
    public func onPhotosImported(activityId: String?) async {
        guard let activityId, !activityId.isEmpty else { return }
        let generation = clientGeneration
        guard let eval = await loadEvaluation(activityId: activityId) else { return }
        guard generation == clientGeneration else { return }
        guard eval.isAnalysisEligible else { return }
        if eval.jobProgress.job?.status == .paused {
            return
        }
        await startAnalysis(activityId: activityId, userOverrideAutoPause: false)
    }

    /// Explicitly starts or resumes background CoreML analysis for `activityId` (e.g. user tapped
    /// **Resume** on the paused progress strip).
    public func resumeAnalysis(activityId: String) async {
        await startAnalysis(activityId: activityId, userOverrideAutoPause: true)
    }

    /// Cooperatively pauses background CoreML analysis for `activityId` and checkpoints
    /// `local_face_jobs`.
    public func pauseAnalysis(activityId: String) async {
        await runner.pause(activityId: activityId, client: client, reason: "Paused", isSystemPause: false)
        _ = await loadEvaluation(activityId: activityId)
    }

    /// Pauses and checkpoints all running background CoreML jobs when the app moves to background.
    public func pauseAllForBackground() async {
        await runner.pauseAllForBackground(client: client)
        for activityId in Array(statesByActivityId.keys) {
            _ = await loadEvaluation(activityId: activityId)
        }
    }

    /// Awaits completion/pause of any running background job for `activityId` (useful in tests).
    public func waitForIdle(activityId: String) async {
        await runner.waitForActivity(activityId: activityId)
    }

    // MARK: - Teacher Actions: Accept Chip, Reject, Review Pick, Not Listed, Dismiss

    /// One-tap **`Name ✓`** acceptance: records `PhotoTag` with `.faceChip` provenance, auto-appends
    /// a quality-gated, non-duplicate reference up to 20 slots if consented, and **never** raises
    /// manual `photo_count`.
    @discardableResult
    public func acceptSuggestion(
        _ suggestion: MobileActivityFaceSuggestion,
        activityId: String
    ) async throws -> MobileAcceptFaceTagResult {
        let result = try await client.acceptFaceSuggestion(
            MobileAcceptFaceTagInput(
                photoId: suggestion.photoId,
                studentId: suggestion.studentId,
                faceId: suggestion.faceId,
                faceBox: suggestion.faceBox,
                source: .faceChip,
                rejectStudentIds: []
            )
        )
        _ = await loadEvaluation(activityId: activityId)
        onVaultDidMutate?()
        if result.triggeredAnalysisReset {
            await startAnalysis(activityId: activityId, userOverrideAutoPause: false)
        }
        return result
    }

    /// Subtle **`×`** rejection on a `Name ✓` chip: writes a synced IoU-keyed `face_rejections` row.
    public func rejectSuggestion(
        _ suggestion: MobileActivityFaceSuggestion,
        activityId: String
    ) async throws {
        try await client.rejectFaceSuggestion(
            photoId: suggestion.photoId,
            studentId: suggestion.studentId,
            faceBox: suggestion.faceBox
        )
        _ = await loadEvaluation(activityId: activityId)
        onVaultDidMutate?()
    }

    /// Review banner candidate chip tap: records `PhotoTag` with `.reviewQueue` provenance without
    /// raising manual `photo_count`.
    @discardableResult
    public func acceptReviewCandidate(
        _ item: MobileActivityReviewQueueItem,
        studentId: String,
        activityId: String
    ) async throws -> MobileAcceptFaceTagResult {
        let result = try await client.acceptFaceSuggestion(
            MobileAcceptFaceTagInput(
                photoId: item.photoId,
                studentId: studentId,
                faceId: item.faceId,
                faceBox: item.faceBox,
                source: .reviewQueue,
                rejectStudentIds: []
            )
        )
        _ = await loadEvaluation(activityId: activityId)
        onVaultDidMutate?()
        if result.triggeredAnalysisReset {
            await startAnalysis(activityId: activityId, userOverrideAutoPause: false)
        }
        return result
    }

    /// Review banner **`Not listed`**: rejects all listed top-3 candidates via IoU-keyed
    /// `face_rejections`, and if `pickedStudentId` is supplied, records a `.reviewQueue` face tag
    /// for that student (never raising manual `photo_count`).
    public func resolveReviewNotListed(
        _ item: MobileActivityReviewQueueItem,
        pickedStudentId: String?,
        activityId: String
    ) async throws {
        let topCandidateIds = item.candidates.map(\.studentId)
        if let pickedStudentId, !pickedStudentId.isEmpty {
            let result = try await client.acceptFaceSuggestion(
                MobileAcceptFaceTagInput(
                    photoId: item.photoId,
                    studentId: pickedStudentId,
                    faceId: item.faceId,
                    faceBox: item.faceBox,
                    source: .reviewQueue,
                    rejectStudentIds: topCandidateIds
                )
            )
            _ = await loadEvaluation(activityId: activityId)
            onVaultDidMutate?()
            if result.triggeredAnalysisReset {
                await startAnalysis(activityId: activityId, userOverrideAutoPause: false)
            }
        } else {
            for candidateId in topCandidateIds {
                try await client.rejectFaceSuggestion(
                    photoId: item.photoId,
                    studentId: candidateId,
                    faceBox: item.faceBox
                )
            }
            _ = await loadEvaluation(activityId: activityId)
            onVaultDidMutate?()
        }
    }

    /// Review banner **`Dismiss`**: writes a synced IoU-keyed `face_dismissals` row so the face
    /// box (e.g. adult/background face) never returns on iPhone or MacBook.
    public func dismissReviewItem(
        _ item: MobileActivityReviewQueueItem,
        activityId: String
    ) async throws {
        try await dismissFaceBox(
            photoId: item.photoId,
            faceBox: item.faceBox,
            activityId: activityId
        )
    }

    /// Writes a synced IoU-keyed `face_dismissals` row directly for `photoId` and `faceBox`
    /// without requiring callers to synthesize a review queue item.
    public func dismissFaceBox(
        photoId: String,
        faceBox: MobileNormalizedFaceBox,
        activityId: String
    ) async throws {
        try await client.dismissFaceBox(photoId: photoId, faceBox: faceBox)
        _ = await loadEvaluation(activityId: activityId)
        onVaultDidMutate?()
    }

    /// Refreshes evaluations ONLY for activities already opened in memory (never an eager scan).
    public func refreshLoadedEvaluations() async {
        for activityId in Array(statesByActivityId.keys) {
            _ = await loadEvaluation(activityId: activityId)
        }
    }

    /// Invoked after `SyncStore` completes a sync: runs `reconcile_face_cache` and reloads any
    /// already-opened activity evaluations so purged students vanish immediately.
    @discardableResult
    public func reconcileAfterSync() async -> MobileFaceCacheReconcileResult? {
        let generation = clientGeneration
        let activeClient = client
        do {
            let result = try await activeClient.reconcileFaceCache(activeModelId: activeModelId)
            guard generation == clientGeneration else { return nil }
            lastReconcileResult = result
            await refreshLoadedEvaluations()
            return result
        } catch {
            guard generation == clientGeneration else { return nil }
            CubbyLog.sync.warning(
                "FaceCache post-sync reconcile skipped/failed: \(error.localizedDescription, privacy: .public)"
            )
            return nil
        }
    }

    // MARK: - Private Helpers

    private func startAnalysis(
        activityId: String,
        userOverrideAutoPause: Bool
    ) async {
        let generation = clientGeneration
        let activeClient = client
        await runner.startOrResume(
            activityId: activityId,
            client: activeClient,
            userOverrideAutoPause: userOverrideAutoPause
        ) { [weak self] update in
            await self?.applyBackgroundUpdate(update, expectedGeneration: generation)
        }
    }

    private func applyBackgroundUpdate(
        _ update: BackgroundFaceAnalysisUpdate,
        expectedGeneration: UInt64
    ) {
        guard expectedGeneration == clientGeneration else { return }
        var current = statesByActivityId[update.activityId] ?? ActivityFaceAnalysisState()
        current.phase = update.phase
        if let eval = update.evaluation {
            current.evaluation = eval
        }
        if case .failed(let message) = update.phase {
            current.errorMessage = message
        } else {
            current.errorMessage = nil
        }
        statesByActivityId[update.activityId] = current
    }

    private func applyLoadedEvaluation(
        _ eval: MobileActivityFaceEvaluation,
        for activityId: String
    ) {
        var current = statesByActivityId[activityId] ?? ActivityFaceAnalysisState()
        current.evaluation = eval
        current.errorMessage = nil

        // Preserve live running phase while runner is active; otherwise derive calm phase from FaceCache.
        if !current.phase.isRunning {
            current.phase = derivePhase(from: eval)
        }
        statesByActivityId[activityId] = current
    }

    private func derivePhase(from eval: MobileActivityFaceEvaluation) -> FaceAnalysisPhase {
        guard eval.isAnalysisEligible else {
            return .idle
        }
        let completed = Int(eval.jobProgress.completedPhotos)
        let total = Int(eval.jobProgress.totalPhotos)
        if eval.jobProgress.pendingPhotos == 0 {
            return total > 0 ? .completed : .idle
        }
        if let job = eval.jobProgress.job {
            switch job.status {
            case .paused:
                let msg = job.message ?? ""
                if msg.localizedCaseInsensitiveContains("battery")
                    || msg.localizedCaseInsensitiveContains("thermal")
                {
                    let reason = Self.extractSystemPauseReason(from: msg)
                    return .pausedBySystem(reason: reason, completed: completed, total: total)
                }
                return .pausedByUser(completed: completed, total: total)
            case .failed:
                return .failed(job.message ?? "Face analysis paused due to an error.")
            case .running:
                return .analysing(completed: completed, total: total)
            case .pending, .completed:
                return .idle
            }
        }
        return .idle
    }

    private static func extractSystemPauseReason(from message: String) -> String {
        if let open = message.firstIndex(of: "("),
           let close = message.firstIndex(of: ")"),
           open < close
        {
            let inner = message[message.index(after: open)..<close]
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !inner.isEmpty {
                return inner
            }
        }
        return "battery/thermal"
    }

    private func startPowerThermalObservation() {
        let stream = powerThermalMonitor.snapshotsStream()
        let runner = self.runner
        monitorTask = Task { [weak self] in
            for await snapshot in stream {
                guard !Task.isCancelled else { break }
                self?.latestPowerThermalSnapshot = snapshot
                await runner.handlePowerThermalChange(snapshot)
            }
        }
    }
}
