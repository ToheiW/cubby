import CryptoKit
import CubbyClient
import Foundation

extension PlanningChatTurnEngine {
    static let backgroundPDFSupportedModels: Set<String> = [
        "gemini-4-hydrogen",
        "gemini-4-neon",
        "gemini-4-carbon",
        "gemini-3.8-flash",
    ]

    // MARK: - Checkpoint Persistence & Recovery (`ADR-0021`)

    var jobScope: String {
        let vaultId = host?.resolvedVaultId ?? ""
        return SHA256.hash(data: Data(vaultId.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    func checkpoint(_ job: GeminiJob) async throws {
        guard activeRequestId == job.request, !Task.isCancelled else { throw CancellationError() }
        setActiveJob(job)
        try await chatDatabase.saveJob(job, scope: jobScope)
        guard activeRequestId == job.request, !Task.isCancelled else { throw CancellationError() }
    }

    func recordRetryDelay(_ attempt: Int, _ date: Date) async throws {
        guard var job = activeJob else { throw CancellationError() }
        job.attempts = attempt
        job.retryAt = date
        try await checkpoint(job)
    }

    func clearPersistedJobIfPresent() {
        if activeJob != nil {
            chatDatabase.clearJob(scope: jobScope)
        }
    }

    func discardSavedJob() {
        cancelScheduledResumeIfNeeded()
        clearPersistedJobIfPresent()
        if case .running = lifecycle {
            setActiveJob(nil)
        } else if case .pausedResumable = lifecycle {
            transitionToIdle()
        }
        background.end(success: false)
    }

    func finishActiveJob() {
        background.end(success: true)
        clearPersistedJobIfPresent()
        setActiveJob(nil)
    }

    func pauseActiveJob(ifGeneration expectedGeneration: UInt64? = nil) {
        guard case .running(let active) = lifecycle,
            let job = active.job
        else {
            return
        }
        if let expectedGeneration, !isCurrentTurn(expectedGeneration) {
            return
        }
        if case .uncertain = job.stage { return }

        // The job is safely checkpointed (and any remote PDF interaction continues server-side).
        // End the iOS background task cleanly before cancelling the local task so iOS does not post
        // a misleading "Task Failed" notification while work is still pending/resumable.
        background.end(success: true)
        advanceGenerationForPause()
        active.task?.cancel()
        transitionToPausedResumable(
            PlanningChatTurnLifecycle.PausedResumableTurn(
                job: job,
                failure: GeminiFailure(message: "Progress saved. Resume when connected."),
                scheduledResumeTask: nil
            )
        )
    }

    func handleLoadedSavedJob(
        _ saved: GeminiJob,
        activeThreadId: String?,
        catalog: GeminiMCPCatalog,
        isOffline: Bool,
        hasConfiguredAPIKey: Bool
    ) async throws {
        guard !isBusy, !isAwaitingConfirmation else { return }
        if saved.thread != activeThreadId {
            chatDatabase.clearJob(scope: jobScope)
            return
        }
        if isOffline || !hasConfiguredAPIKey {
            transitionToPausedResumable(
                PlanningChatTurnLifecycle.PausedResumableTurn(
                    job: saved,
                    failure: GeminiFailure(message: "Progress saved. Waiting for a connection or API key."),
                    scheduledResumeTask: nil
                )
            )
            return
        }
        try await restoreSavedJob(saved, catalog: catalog)
    }

    func restoreSavedJob(_ job: GeminiJob, catalog: GeminiMCPCatalog) async throws {
        guard let host,
            !isBusy,
            !isAwaitingConfirmation,
            host.activeThreadId == job.thread,
            let key = try keychain.readGeminiAPIKey(),
            !key.isEmpty
        else {
            return
        }

        let currentTime = retryPolicy.now()
        if let retryAt = job.retryAt, retryAt.timeIntervalSince(currentTime) > 0.001 {
            let waitSeconds = min(86_400, max(0, retryAt.timeIntervalSince(currentTime)))
            var paused = PlanningChatTurnLifecycle.PausedResumableTurn(
                job: job,
                failure: GeminiFailure(
                    message: "Waiting to retry at \(retryAt.formatted(date: .omitted, time: .standard))."
                ),
                scheduledResumeTask: nil
            )
            let sleepFn = retryPolicy.sleep
            let timerTask = Task { @MainActor [weak self] in
                do {
                    try await sleepFn(.seconds(waitSeconds))
                } catch {
                    return
                }
                guard let self else { return }
                self.clearScheduledResumeTaskIfPaused()
                await self.host?.triggerResumeReload()
            }
            paused.scheduledResumeTask = timerTask
            transitionToPausedResumable(paused)
            return
        }

        cancelScheduledResumeIfNeeded()
        turnGuidance = job.guidance

        if case .uncertain = job.stage {
            chatDatabase.clearJob(scope: jobScope)
            failWithoutActiveTurn(
                GeminiFailure(
                    message: "A tool was interrupted. Check the Vault before repeating that action.",
                    isRetryable: false
                )
            )
            return
        }

        if case .version(let material, let base, let refinement, let number) = job.stage {
            guard let item = host.previewsByMaterialId[material],
                !item.versions.contains(where: { $0.versionNumber == number }),
                let index = item.versions.firstIndex(where: { $0.id == base })
            else {
                chatDatabase.clearJob(scope: jobScope)
                transitionToIdle()
                return
            }
            host.previewsByMaterialId[material]?.displayedVersionIndex = index
            await runPreviewVersion(
                materialId: material,
                refinementInstructions: refinement,
                recovering: job,
                apiKey: key
            )
            return
        }

        guard let assistant = job.assistant else {
            chatDatabase.clearJob(scope: jobScope)
            transitionToIdle()
            return
        }

        let generation = beginRunningTurn(
            requestId: job.request,
            initialPhase: .streaming,
            initialJob: job,
            progressText: "Resuming saved work…"
        )

        if let user = job.user, !host.messages.contains(where: { $0.id == user.id }) {
            do {
                try await chatDatabase.upsertMessage(user)
            } catch {
                if isCurrentTurn(generation) { pauseActiveJob(ifGeneration: generation) }
                throw error
            }
            guard isCurrentTurn(generation) else { return }
            host.messages.append(user)
        }
        host.messages.removeAll { $0.id == assistant.id }
        host.messages.append(assistant)

        let execution = TurnExecutionContext(
            generation: generation,
            requestId: job.request,
            threadId: job.thread,
            assistantMessageId: assistant.id,
            apiKey: key,
            catalog: catalog,
            systemInstruction: job.system,
            toolPolicy: job.policy
        )

        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            defer {
                if self.isCurrentTurn(generation) {
                    self.setProgressText(nil, generation: generation)
                    self.finishTaskCleanupIfStillRunning(generation: generation)
                }
            }
            switch job.stage {
            case .stream:
                await self.runToolLoop(
                    context: execution,
                    contents: job.contents,
                    startRound: job.round,
                    pendingUserCommit: nil
                )
            case .tools(let calls, let responses):
                await self.continueBatchAndLoop(
                    context: execution,
                    remainingCalls: calls,
                    collectedResponses: responses,
                    loopContents: job.contents,
                    roundIndex: job.round
                )
            case .uncertain, .version:
                break
            }
        }
        attachTask(task, forGeneration: generation)
    }

    // MARK: - ADR-0021 Privacy Routing & Resumable PDF Orchestration

    /// Classroom tool history and Unsorted Note prompts MUST skip background stored PDF generation
    /// and route through standard generation (`ADR-0021`).
    var isClassroomThread: Bool {
        guard let host else { return false }
        return host.messages.contains { message in
            message.text.localizedCaseInsensitiveContains("Unsorted Note")
                || message.toolActivities.contains { activity in
                    [
                        "class", "student", "observation", "report", "unsorted", "roster",
                        "milestone", "coverage", "photo_activit", "collation", "pulse",
                        "planning_insights",
                    ].contains { activity.toolName.contains($0) }
                }
        }
    }

    /// Picks a fast, low-cost Flash model for standalone PDF code generation so heavy chat models
    /// do not burn expensive tokens writing ReportLab scripts. Falls back to `fallback` if no Flash
    /// model exists in the loaded catalog.
    func preferredPDFModel(fallback: String) -> String {
        if fallback.contains("flash") { return fallback }
        guard let catalog = host?.preferences.catalog else {
            return GeminiDefaults.defaultPDFModel
        }
        let standardFlash = catalog.filter { $0.contains("flash") && !$0.contains("lite") }
        if standardFlash.contains(GeminiDefaults.defaultPDFModel) {
            return GeminiDefaults.defaultPDFModel
        }
        if let best = standardFlash.max(by: { $0.localizedStandardCompare($1) == .orderedAscending }) {
            return best
        }
        let liteFlash = catalog.filter { $0.contains("flash") }
        if let bestLite = liteFlash.max(by: { $0.localizedStandardCompare($1) == .orderedAscending }) {
            return bestLite
        }
        return fallback
    }

    func generateResumablePDF(
        apiKey: String,
        brief: String,
        generation: UInt64
    ) async throws -> Data {
        guard let host, isCurrentTurn(generation), var job = activeJob else {
            throw CancellationError()
        }

        var pdfModel = preferredPDFModel(fallback: job.model)
        let pdfThinking = host.thinkingLevel.pdfValue
        let canUseStoredPDF: (String, GeminiJob) -> Bool = { [weak self] model, currentJob in
            guard let self else { return false }
            return self.transport.supportsBackgroundPDF
                && Self.backgroundPDFSupportedModels.contains(model)
                && !self.isClassroomThread
                && (currentJob.approvedBrief == nil || currentJob.approvedBrief == brief)
        }

        var useStoredPDF = canUseStoredPDF(pdfModel, job)
        defer { setProgressText(nil, generation: generation) }
        let status: (String?) -> Void = { [weak self] text in
            self?.setProgressText(text ?? "Preparing PDF…", generation: generation)
        }
        status(nil)

        do {
            var needsFallback = pdfStdoutFallbackModels.contains(pdfModel)

            if useStoredPDF, job.interaction == nil {
                do {
                    do {
                        job.interaction = try await GeminiRetry.run(
                            policy: retryPolicy,
                            status: status,
                            previousAttempts: job.attempts,
                            schedule: recordRetryDelay
                        ) {
                            try await self.transport.startBackgroundPDF(
                                apiKey: apiKey,
                                model: pdfModel,
                                brief: brief,
                                includeStdoutFallback: needsFallback,
                                thinkingLevel: pdfThinking
                            )
                        }
                        job.attempts = 0
                        job.retryAt = nil
                        try await checkpoint(job)
                    } catch GeminiTransportError.httpStatus(404, _) where pdfModel != job.model {
                        pdfModel = job.model
                        needsFallback = pdfStdoutFallbackModels.contains(pdfModel)
                        useStoredPDF = canUseStoredPDF(pdfModel, job)
                        if useStoredPDF {
                            job.interaction = try await GeminiRetry.run(
                                policy: retryPolicy,
                                status: status,
                                previousAttempts: 0,
                                schedule: recordRetryDelay
                            ) {
                                try await self.transport.startBackgroundPDF(
                                    apiKey: apiKey,
                                    model: pdfModel,
                                    brief: brief,
                                    includeStdoutFallback: needsFallback,
                                    thinkingLevel: pdfThinking
                                )
                            }
                            job.attempts = 0
                            job.retryAt = nil
                            try await checkpoint(job)
                        }
                    }
                } catch GeminiTransportError.httpStatus(400, let detail)
                    where detail.localizedCaseInsensitiveContains("not support")
                {
                    job.approvedBrief = ""
                    try await checkpoint(job)
                }
            }

            let bytes: Data
            if let interactionId = job.interaction {
                switch try await pollBackgroundPDF(
                    apiKey: apiKey,
                    interactionId: interactionId,
                    job: &job,
                    generation: generation,
                    status: status
                ) {
                case .completed(let data):
                    bytes = data
                case .missingPDF:
                    guard !needsFallback else {
                        throw GeminiTransportError.decodingError(
                            URLSessionGeminiTransport.interactionPDFMissingError
                        )
                    }
                    pdfStdoutFallbackModels.insert(pdfModel)
                    job.interaction = try await GeminiRetry.run(
                        policy: retryPolicy,
                        status: status,
                        previousAttempts: 0,
                        schedule: recordRetryDelay
                    ) {
                        try await self.transport.startBackgroundPDF(
                            apiKey: apiKey,
                            model: pdfModel,
                            brief: brief,
                            includeStdoutFallback: true,
                            thinkingLevel: pdfThinking
                        )
                    }
                    job.attempts = 0
                    job.retryAt = nil
                    try await checkpoint(job)
                    guard let retryId = job.interaction else { throw CancellationError() }
                    switch try await pollBackgroundPDF(
                        apiKey: apiKey,
                        interactionId: retryId,
                        job: &job,
                        generation: generation,
                        status: status
                    ) {
                    case .completed(let data):
                        bytes = data
                    case .missingPDF:
                        throw GeminiTransportError.decodingError(
                            URLSessionGeminiTransport.interactionPDFMissingError
                        )
                    }
                }
            } else {
                do {
                    bytes = try await GeminiRetry.run(
                        policy: retryPolicy,
                        status: status,
                        previousAttempts: job.attempts,
                        schedule: recordRetryDelay
                    ) {
                        try await self.transport.generatePDF(
                            apiKey: apiKey,
                            model: pdfModel,
                            brief: brief,
                            thinkingLevel: pdfThinking
                        )
                    }
                } catch GeminiTransportError.httpStatus(404, _) where pdfModel != job.model {
                    pdfModel = job.model
                    bytes = try await GeminiRetry.run(
                        policy: retryPolicy,
                        status: status,
                        previousAttempts: 0,
                        schedule: recordRetryDelay
                    ) {
                        try await self.transport.generatePDF(
                            apiKey: apiKey,
                            model: pdfModel,
                            brief: brief,
                            thinkingLevel: pdfThinking
                        )
                    }
                }
            }

            try Task.checkCancellation()
            guard isCurrentTurn(generation) else { throw CancellationError() }
            background.advance(to: .checking)
            if job.policy.explicitSaveRequested || job.policy.explicitAttachRequested {
                job.stage = .uncertain(GeminiMCPHost.generatePDFToolName)
                try await checkpoint(job)
            }
            return bytes
        } catch {
            if isCurrentTurn(generation),
                retryPolicy.pausesOnTransientFailure,
                GeminiRetry.transient(error)
            {
                pauseActiveJob(ifGeneration: generation)
                throw CancellationError()
            }
            throw error
        }
    }

    private enum PollResolution {
        case completed(Data)
        case missingPDF
    }

    private func pollBackgroundPDF(
        apiKey: String,
        interactionId: String,
        job: inout GeminiJob,
        generation: UInt64,
        status: @escaping (String?) -> Void
    ) async throws -> PollResolution {
        for poll in 0..<retryPolicy.maxBackgroundPDFPolls {
            setProgressText(
                "Gemini is preparing your PDF. You can lock your phone.",
                generation: generation
            )
            background.heartbeat()
            let pollResult = try await GeminiRetry.run(
                policy: retryPolicy,
                status: status,
                previousAttempts: job.attempts,
                schedule: recordRetryDelay
            ) {
                try await self.transport.pollBackgroundPDF(
                    apiKey: apiKey,
                    interactionId: interactionId
                )
            }
            if activeJob?.retryAt != nil {
                job.retryAt = nil
                job.attempts = 0
                try await checkpoint(job)
            }
            switch pollResult {
            case .completed(let data):
                return .completed(data)
            case .missingPDF:
                return .missingPDF
            case .inProgress:
                try await retryPolicy.sleep(retryPolicy.pollInterval(poll))
            }
        }
        throw URLError(.timedOut)
    }
}
