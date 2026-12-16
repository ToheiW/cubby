import CubbyClient
import CubbyFaceCoreML
import Foundation
import os

/// Progress & evaluation update emitted off-`MainActor` from `BackgroundFaceAnalysisRunner`.
public nonisolated struct BackgroundFaceAnalysisUpdate: Sendable {
    public let activityId: String
    public let phase: FaceAnalysisPhase
    public let evaluation: MobileActivityFaceEvaluation?

    public init(
        activityId: String,
        phase: FaceAnalysisPhase,
        evaluation: MobileActivityFaceEvaluation?
    ) {
        self.activityId = activityId
        self.phase = phase
        self.evaluation = evaluation
    }
}

/// Dedicated off-`MainActor` background CoreML analysis actor (`ADR-0019`, Ticket 07).
///
/// - Executes CoreML inference (`CubbyFaceCoreML`) and `FaceCache` checkpointing inside
///   `Task.detached(priority: .utility)`, never blocking `MainActor` scrolling or taps.
/// - Strictly gates on `plan.isEligible` (≥ 1 opted-in rostered student with ≥ 1 reference).
/// - Hydrates missing synced enrolment/photo references before matching Activity photos.
/// - Checkpoints `local_face_jobs` on every processed photo, pause, cancel, or backgrounding.
/// - Skips unreadable/missing photos cleanly via `markPhotoFaceUnreadable`.
/// - Automatically pauses under Low Power Mode or `thermalState >= .serious`.
/// - Throttles UI update callbacks cleanly.
public actor BackgroundFaceAnalysisRunner {
    private static let logger = Logger(
        subsystem: "com.cubby.lessonvault",
        category: "FaceAnalysis"
    )

    private struct ActiveJob {
        var task: Task<Void, Never>?
        var pauseRequested: Bool = false
        var pauseReason: String? = nil
        var isSystemPause: Bool = false
        var overrideAutoPause: Bool = false
        var lastCompletedPhotoId: String? = nil
        var lastEmitTime: ContinuousClock.Instant? = nil
        var lastEvalEmitTime: ContinuousClock.Instant? = nil
    }

    private let inference: any FaceInferenceExecutor
    private let powerThermalMonitor: any DevicePowerThermalMonitor
    private let uiThrottleInterval: Duration
    private let evaluationRefreshInterval: Duration
    private var activeJobs: [String: ActiveJob] = [:]

    public nonisolated var modelId: String {
        inference.modelId
    }

    public init(
        inference: any FaceInferenceExecutor = LiveCoreMLFaceInferenceExecutor(),
        powerThermalMonitor: any DevicePowerThermalMonitor = LiveProcessInfoPowerThermalMonitor(),
        uiThrottleInterval: Duration = .milliseconds(250),
        evaluationRefreshInterval: Duration? = nil
    ) {
        self.inference = inference
        self.powerThermalMonitor = powerThermalMonitor
        self.uiThrottleInterval = uiThrottleInterval
        self.evaluationRefreshInterval = evaluationRefreshInterval
            ?? (uiThrottleInterval == .zero ? .zero : .milliseconds(2500))
    }

    public func isRunning(activityId: String) -> Bool {
        activeJobs[activityId]?.task != nil
    }

    /// Starts (or resumes) background analysis for `activityId` on a detached `.utility` task.
    /// Returns immediately if already running; awaits completion only when callers call `waitForIdle`.
    public func startOrResume(
        activityId: String,
        client: CubbyClient,
        userOverrideAutoPause: Bool,
        onUpdate: @escaping @Sendable (BackgroundFaceAnalysisUpdate) async -> Void
    ) {
        if let existing = activeJobs[activityId], existing.task != nil {
            if userOverrideAutoPause {
                activeJobs[activityId]?.overrideAutoPause = true
                activeJobs[activityId]?.pauseRequested = false
                activeJobs[activityId]?.isSystemPause = false
            }
            return
        }

        var job = ActiveJob(overrideAutoPause: userOverrideAutoPause)
        let detachedTask = Task.detached(priority: .userInitiated) { [weak self] in
            guard let self else { return }
            await self.runActivityLoop(
                activityId: activityId,
                client: client,
                onUpdate: onUpdate
            )
        }
        job.task = detachedTask
        activeJobs[activityId] = job
    }

    /// Cooperatively pauses an active job and awaits its `local_face_jobs` checkpoint.
    public func pause(
        activityId: String,
        client: CubbyClient,
        reason: String? = nil,
        isSystemPause: Bool = false
    ) async {
        if var job = activeJobs[activityId] {
            job.pauseRequested = true
            job.pauseReason = reason
            job.isSystemPause = isSystemPause
            activeJobs[activityId] = job
            if let task = job.task {
                await task.value
                return
            }
        }

        // If no loop was actively running, persist the paused state directly in FaceCache.
        let model = inference.modelId
        let eval = try? await client.activityFaceEvaluation(
            activityId: activityId,
            activeModelId: model
        )
        let cursor = eval?.jobProgress.job?.cursorPhotoId
        _ = try? await client.checkpointLocalFaceJob(
            activityId: activityId,
            status: .paused,
            cursorPhotoId: cursor,
            message: reason ?? "Paused"
        )
    }

    /// Pauses and checkpoints all active background analysis tasks (e.g. when app enters background).
    public func pauseAllForBackground(client: CubbyClient) async {
        let ids = Array(activeJobs.keys)
        for activityId in ids {
            await pause(
                activityId: activityId,
                client: client,
                reason: "Paused in background",
                isSystemPause: false
            )
        }
    }

    /// Cancels all active tasks immediately without waiting (used during Vault switch/reset).
    public func cancelAll() async {
        let tasks = activeJobs.values.compactMap(\.task)
        for activityId in activeJobs.keys {
            activeJobs[activityId]?.pauseRequested = true
            activeJobs[activityId]?.task?.cancel()
        }
        for task in tasks {
            await task.value
        }
        activeJobs.removeAll()
    }

    /// Reacts to live system Low Power / thermal changes, auto-pausing any running analysis jobs.
    public func handlePowerThermalChange(_ snapshot: DevicePowerThermalSnapshot) {
        guard snapshot.shouldPauseAnalysis else { return }
        let reason = snapshot.pauseReasonLabel ?? "battery/thermal"
        for (activityId, job) in activeJobs where job.task != nil {
            if !job.overrideAutoPause || snapshot.isCriticalThermal {
                activeJobs[activityId]?.pauseRequested = true
                activeJobs[activityId]?.isSystemPause = true
                activeJobs[activityId]?.pauseReason = reason
            }
        }
    }

    /// Awaits any currently active task for `activityId` (primarily used by tests & clean shutdown).
    public func waitForActivity(activityId: String) async {
        if let task = activeJobs[activityId]?.task {
            await task.value
        }
    }

    // MARK: - Private Analysis Loop

    private func checkPauseDirective(
        activityId: String
    ) -> (shouldPause: Bool, isSystem: Bool, reason: String) {
        if Task.isCancelled {
            return (true, false, "Paused")
        }
        if let job = activeJobs[activityId], job.pauseRequested {
            return (
                true,
                job.isSystemPause,
                job.pauseReason ?? (job.isSystemPause ? "battery/thermal" : "Paused")
            )
        }
        let snapshot = powerThermalMonitor.currentSnapshot()
        let overrideAuto = activeJobs[activityId]?.overrideAutoPause ?? false
        if snapshot.shouldPauseAnalysis && (!overrideAuto || snapshot.isCriticalThermal) {
            return (true, true, snapshot.pauseReasonLabel ?? "battery/thermal")
        }
        return (false, false, "")
    }

    private func recordLastCompletedPhoto(_ photoId: String?, for activityId: String) {
        activeJobs[activityId]?.lastCompletedPhotoId = photoId
    }

    private func lastCompletedPhoto(for activityId: String) -> String? {
        activeJobs[activityId]?.lastCompletedPhotoId
    }

    private func finishJobEntry(activityId: String) {
        activeJobs.removeValue(forKey: activityId)
    }

    private func shouldEmitUpdate(
        activityId: String,
        now: ContinuousClock.Instant,
        force: Bool
    ) -> Bool {
        if !force,
           let last = activeJobs[activityId]?.lastEmitTime,
           last.duration(to: now) < uiThrottleInterval
        {
            return false
        }
        activeJobs[activityId]?.lastEmitTime = now
        return true
    }

    private func runActivityLoop(
        activityId: String,
        client: CubbyClient,
        onUpdate: @escaping @Sendable (BackgroundFaceAnalysisUpdate) async -> Void
    ) async {
        defer { finishJobEntry(activityId: activityId) }

        let activeModelId = inference.modelId
        let clock = ContinuousClock()

        func emitUpdate(
            phase: FaceAnalysisPhase,
            evaluation: MobileActivityFaceEvaluation?,
            force: Bool
        ) async {
            let now = clock.now
            guard shouldEmitUpdate(activityId: activityId, now: now, force: force) else {
                return
            }
            await onUpdate(
                BackgroundFaceAnalysisUpdate(
                    activityId: activityId,
                    phase: phase,
                    evaluation: evaluation
                )
            )
        }

        do {
            // 1. Check eligibility and missing synced references.
            var plan = try await client.prepareActivityFaceAnalysis(
                activityId: activityId,
                activeModelId: activeModelId
            )

            guard plan.isEligible else {
                let eval = try await client.activityFaceEvaluation(
                    activityId: activityId,
                    activeModelId: activeModelId
                )
                await emitUpdate(phase: .idle, evaluation: eval, force: true)
                return
            }

            // 2. Check battery/thermal BEFORE doing any CoreML inference.
            let initialPause = checkPauseDirective(activityId: activityId)
            if initialPause.shouldPause {
                let completed = Int(plan.jobProgress.completedPhotos)
                let total = Int(plan.jobProgress.totalPhotos)
                let checkpointMsg = initialPause.isSystem
                    ? "Paused (\(initialPause.reason))"
                    : initialPause.reason
                _ = try? await client.checkpointLocalFaceJob(
                    activityId: activityId,
                    status: .paused,
                    cursorPhotoId: plan.jobProgress.job?.cursorPhotoId,
                    message: checkpointMsg
                )
                let eval = try? await client.activityFaceEvaluation(
                    activityId: activityId,
                    activeModelId: activeModelId
                )
                let phase: FaceAnalysisPhase = initialPause.isSystem
                    ? .pausedBySystem(reason: initialPause.reason, completed: completed, total: total)
                    : .pausedByUser(completed: completed, total: total)
                await emitUpdate(phase: phase, evaluation: eval, force: true)
                return
            }

            // 3. Hydrate any missing synced enrolment / photo-backed references on device first.
            if !plan.missingReferences.isEmpty {
                let completed = Int(plan.jobProgress.completedPhotos)
                let total = Int(plan.jobProgress.totalPhotos)
                await emitUpdate(
                    phase: .analysing(completed: completed, total: total),
                    evaluation: nil,
                    force: true
                )

                for missingRef in plan.missingReferences {
                    let directive = checkPauseDirective(activityId: activityId)
                    if directive.shouldPause {
                        let checkpointMsg = directive.isSystem
                            ? "Paused (\(directive.reason))"
                            : directive.reason
                        _ = try? await client.checkpointLocalFaceJob(
                            activityId: activityId,
                            status: .paused,
                            cursorPhotoId: lastCompletedPhoto(for: activityId)
                                ?? plan.jobProgress.job?.cursorPhotoId,
                            message: checkpointMsg
                        )
                        let eval = try? await client.activityFaceEvaluation(
                            activityId: activityId,
                            activeModelId: activeModelId
                        )
                        let phase: FaceAnalysisPhase = directive.isSystem
                            ? .pausedBySystem(
                                reason: directive.reason,
                                completed: completed,
                                total: total
                            )
                            : .pausedByUser(completed: completed, total: total)
                        await emitUpdate(phase: phase, evaluation: eval, force: true)
                        return
                    }

                    await hydrateMissingReference(
                        missingRef,
                        client: client,
                        activeModelId: activeModelId
                    )
                }

                // Re-query plan because hydrating new references may reset stale photos.
                plan = try await client.prepareActivityFaceAnalysis(
                    activityId: activityId,
                    activeModelId: activeModelId
                )
            }

            // If everything is already analysed, mark completed and emit evaluation.
            guard plan.nextPhotoId != nil else {
                _ = try? await client.checkpointLocalFaceJob(
                    activityId: activityId,
                    status: .completed,
                    cursorPhotoId: nil,
                    message: nil
                )
                let eval = try await client.activityFaceEvaluation(
                    activityId: activityId,
                    activeModelId: activeModelId
                )
                await emitUpdate(phase: .completed, evaluation: eval, force: true)
                return
            }

            // 4. Mark job running and emit initial progress.
            _ = try? await client.checkpointLocalFaceJob(
                activityId: activityId,
                status: .running,
                cursorPhotoId: plan.jobProgress.job?.cursorPhotoId,
                message: nil
            )
            await emitUpdate(
                phase: .analysing(
                    completed: Int(plan.jobProgress.completedPhotos),
                    total: Int(plan.jobProgress.totalPhotos)
                ),
                evaluation: nil,
                force: true
            )

            // 5. Resumable per-photo inference loop consuming the precomputed pending batch
            //    without re-querying `prepareActivityFaceAnalysis` after every photo, while
            //    overlapping `ImageIO` decoding of photo N+1 with CoreML inference on photo N.
            var pendingBatch = plan.pendingPhotos
            var completedCount = Int(plan.jobProgress.completedPhotos)
            var totalCount = Int(plan.jobProgress.totalPhotos)

            while !pendingBatch.isEmpty {
                var prefetchedNext: (photoId: String, task: Task<Result<PrefetchedFaceImage?, Error>, Never>)? = nil

                func startPrefetchIfAvailable(for target: MobilePendingPhotoTarget) -> (photoId: String, task: Task<Result<PrefetchedFaceImage?, Error>, Never>)? {
                    guard let path = target.localFilePath, !path.isEmpty else { return nil }
                    let executor = self.inference
                    let url = URL(fileURLWithPath: path)
                    let task = Task.detached(priority: .userInitiated) { () -> Result<PrefetchedFaceImage?, Error> in
                        do {
                            return .success(try await executor.prefetchPhoto(at: url))
                        } catch {
                            return .failure(error)
                        }
                    }
                    return (target.photoId, task)
                }

                for idx in pendingBatch.indices {
                    let target = pendingBatch[idx]
                    let photoId = target.photoId

                    let directive = checkPauseDirective(activityId: activityId)
                    if directive.shouldPause {
                        prefetchedNext?.task.cancel()
                        let checkpointMsg = directive.isSystem
                            ? "Paused (\(directive.reason))"
                            : directive.reason
                        _ = try? await client.checkpointLocalFaceJob(
                            activityId: activityId,
                            status: .paused,
                            cursorPhotoId: lastCompletedPhoto(for: activityId)
                                ?? plan.jobProgress.job?.cursorPhotoId,
                            message: checkpointMsg
                        )
                        let eval = try? await client.activityFaceEvaluation(
                            activityId: activityId,
                            activeModelId: activeModelId
                        )
                        let phase: FaceAnalysisPhase = directive.isSystem
                            ? .pausedBySystem(
                                reason: directive.reason,
                                completed: completedCount,
                                total: totalCount
                            )
                            : .pausedByUser(completed: completedCount, total: totalCount)
                        await emitUpdate(phase: phase, evaluation: eval, force: true)
                        return
                    }

                    // Consume any prefetched image for the current photo and kick off prefetch
                    // for the next photo so ImageIO decode overlaps with CoreML inference.
                    let currentPrefetch = (prefetchedNext?.photoId == photoId) ? prefetchedNext?.task : nil
                    if prefetchedNext?.photoId != photoId {
                        prefetchedNext?.task.cancel()
                    }
                    if idx + 1 < pendingBatch.count {
                        prefetchedNext = startPrefetchIfAvailable(for: pendingBatch[idx + 1])
                    } else {
                        prefetchedNext = nil
                    }

                    if let localPath = target.localFilePath, !localPath.isEmpty {
                        let prefetchedResult = await currentPrefetch?.value
                        await analyseSinglePhoto(
                            photoId: photoId,
                            localPath: localPath,
                            prefetchedResult: prefetchedResult,
                            client: client,
                            activeModelId: activeModelId
                        )
                    } else {
                        currentPrefetch?.cancel()
                        try? await client.markPhotoFaceUnreadable(
                            photoId: photoId,
                            modelId: activeModelId,
                            reason: "file_not_found: Photo file is not present on this device yet."
                        )
                    }

                    completedCount = min(completedCount + 1, totalCount)
                    recordLastCompletedPhoto(photoId, for: activityId)
                    _ = try? await client.checkpointLocalFaceJob(
                        activityId: activityId,
                        status: .running,
                        cursorPhotoId: photoId,
                        message: nil
                    )

                    // Throttled UI progress updates (cheap) + less-frequent full evaluation refresh
                    // (avoiding O(P^2) re-scoring on every single photo).
                    let now = clock.now
                    let lastEmit = activeJobs[activityId]?.lastEmitTime
                    let shouldEmitProgress = lastEmit == nil
                        || (lastEmit?.duration(to: now) ?? .zero) >= uiThrottleInterval
                    if shouldEmitProgress {
                        let lastEval = activeJobs[activityId]?.lastEvalEmitTime
                        let shouldRefreshEval = lastEval == nil
                            || (lastEval?.duration(to: now) ?? .zero) >= evaluationRefreshInterval
                        var eval: MobileActivityFaceEvaluation? = nil
                        if shouldRefreshEval {
                            eval = try? await client.activityFaceEvaluation(
                                activityId: activityId,
                                activeModelId: activeModelId
                            )
                            activeJobs[activityId]?.lastEvalEmitTime = now
                        }
                        await emitUpdate(
                            phase: .analysing(completed: completedCount, total: totalCount),
                            evaluation: eval,
                            force: false
                        )
                    }
                }

                prefetchedNext?.task.cancel()

                // Re-query plan once at the end of the batch in case new photos were imported mid-run.
                plan = try await client.prepareActivityFaceAnalysis(
                    activityId: activityId,
                    activeModelId: activeModelId
                )
                pendingBatch = plan.pendingPhotos
                completedCount = Int(plan.jobProgress.completedPhotos)
                totalCount = Int(plan.jobProgress.totalPhotos)
            }

            // 6. Final completion checkpoint.
            _ = try? await client.checkpointLocalFaceJob(
                activityId: activityId,
                status: .completed,
                cursorPhotoId: nil,
                message: nil
            )
            let finalEval = try await client.activityFaceEvaluation(
                activityId: activityId,
                activeModelId: activeModelId
            )
            await emitUpdate(phase: .completed, evaluation: finalEval, force: true)
        } catch {
            Self.logger.error(
                "Background face analysis failed activityId=\(activityId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            _ = try? await client.checkpointLocalFaceJob(
                activityId: activityId,
                status: .failed,
                cursorPhotoId: lastCompletedPhoto(for: activityId),
                message: error.localizedDescription
            )
            await emitUpdate(
                phase: .failed(error.localizedDescription),
                evaluation: nil,
                force: true
            )
        }
    }

    private func hydrateMissingReference(
        _ target: MobilePendingReferenceTarget,
        client: CubbyClient,
        activeModelId: String
    ) async {
        switch target {
        case .enrolment(let faceReferenceId, _, let localFilePath, let expectedBox):
            guard FileManager.default.fileExists(atPath: localFilePath) else {
                Self.logger.warning(
                    "Skipping missing enrolment reference id=\(faceReferenceId, privacy: .public)"
                )
                return
            }
            do {
                let output = try await inference.detectAndEmbedEnrolment(
                    at: URL(fileURLWithPath: localFilePath)
                )
                guard let selected = selectBestMatchingFace(
                    in: output.faces,
                    expectedBox: expectedBox
                ) else {
                    Self.logger.warning(
                        "No face detected while hydrating enrolment reference id=\(faceReferenceId, privacy: .public)"
                    )
                    return
                }
                _ = try await client.storeFaceEnrolmentEmbedding(
                    faceReferenceId: faceReferenceId,
                    modelId: output.modelId,
                    embedding: selected.embedding
                )
            } catch {
                Self.logger.warning(
                    "Failed hydrating enrolment reference id=\(faceReferenceId, privacy: .public): \(error.localizedDescription, privacy: .public)"
                )
            }

        case .photo(_, _, let photoId, let localFilePath, _):
            guard FileManager.default.fileExists(atPath: localFilePath) else {
                Self.logger.info(
                    "Skipping offloaded/missing photo reference id=\(photoId, privacy: .public)"
                )
                return
            }
            await analyseSinglePhoto(
                photoId: photoId,
                localPath: localFilePath,
                client: client,
                activeModelId: activeModelId,
                markUnreadableOnFileNotFound: false
            )
        }
    }

    private func analyseSinglePhoto(
        photoId: String,
        localPath: String,
        prefetchedResult: Result<PrefetchedFaceImage?, Error>? = nil,
        client: CubbyClient,
        activeModelId: String,
        markUnreadableOnFileNotFound: Bool = true
    ) async {
        do {
            let output: FaceInferenceOutput
            if let prefetchedResult {
                switch prefetchedResult {
                case .success(let maybeImage):
                    if let image = maybeImage {
                        output = try await inference.detectAndEmbedPhoto(prefetched: image)
                    } else {
                        output = try await inference.detectAndEmbedPhoto(
                            at: URL(fileURLWithPath: localPath)
                        )
                    }
                case .failure(let prefetchError):
                    throw prefetchError
                }
            } else {
                output = try await inference.detectAndEmbedPhoto(
                    at: URL(fileURLWithPath: localPath)
                )
            }
            let faces = output.faces.map { face in
                MobileDetectedFaceInput(
                    faceBox: MobileNormalizedFaceBox(
                        x: face.faceBox.x,
                        y: face.faceBox.y,
                        w: face.faceBox.w,
                        h: face.faceBox.h
                    ),
                    pixelWidth: face.pixelWidth,
                    score: face.score,
                    sharpness: face.sharpness,
                    frontal: face.frontal,
                    embedding: face.embedding
                )
            }
            _ = try await client.recordPhotoFaceAnalysis(
                photoId: photoId,
                modelId: output.modelId,
                faces: faces
            )
        } catch let coreMLError as FaceCoreMLError {
            switch coreMLError {
            case .unreadableImage(let code, let message):
                if code == .fileNotFound && !markUnreadableOnFileNotFound {
                    Self.logger.info(
                        "Skipping offloaded/missing photo reference during inference id=\(photoId, privacy: .public)"
                    )
                    return
                }
                try? await client.markPhotoFaceUnreadable(
                    photoId: photoId,
                    modelId: activeModelId,
                    reason: "\(code.rawValue): \(message)"
                )
            default:
                try? await client.markPhotoFaceUnreadable(
                    photoId: photoId,
                    modelId: activeModelId,
                    reason: "decode_failed: \(coreMLError.localizedDescription)"
                )
            }
        } catch {
            try? await client.markPhotoFaceUnreadable(
                photoId: photoId,
                modelId: activeModelId,
                reason: "decode_failed: \(error.localizedDescription)"
            )
        }
    }

    private func selectBestMatchingFace(
        in faces: [DetectedFaceResult],
        expectedBox: MobileNormalizedFaceBox
    ) -> DetectedFaceResult? {
        guard !faces.isEmpty else { return nil }
        let target = NormalizedFaceBox(
            x: expectedBox.x,
            y: expectedBox.y,
            w: expectedBox.w,
            h: expectedBox.h
        )
        var bestByIoU: (Double, DetectedFaceResult)? = nil
        for face in faces {
            let iou = FaceGeometry.bboxIoU(target, face.faceBox)
            if iou >= 0.5, bestByIoU == nil || iou > bestByIoU!.0 {
                bestByIoU = (iou, face)
            }
        }
        if let matched = bestByIoU?.1 {
            return matched
        }
        // Fallback to highest-confidence face when enrolment crop shifted slightly across model runs.
        return faces.max(by: { $0.score < $1.score })
    }
}
