import CryptoKit
import CubbyClient
import Foundation

extension GeminiStore {
    var jobScope: String {
        SHA256.hash(data: Data(resolvedVaultId.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    func checkpoint(_ job: GeminiJob) async throws {
        guard activeRequestId == job.request, !Task.isCancelled else { throw CancellationError() }
        currentJob = job
        try await chatDatabase.saveJob(job, scope: jobScope)
        guard activeRequestId == job.request, !Task.isCancelled else { throw CancellationError() }
    }

    func recordDelay(_ attempt: Int, _ date: Date) async throws {
        guard var job = currentJob else { throw CancellationError() }
        job.attempts = attempt
        job.retryAt = date
        try await checkpoint(job)
    }

    func discardJob() {
        if resumePending { activeTask?.cancel(); activeTask = nil }
        if currentJob != nil { chatDatabase.clearJob(scope: jobScope) }
        currentJob = nil
        resumePending = false
        progressText = nil
        background.end(success: false)
    }

    func finishJob() {
        background.end(success: true)
        discardJob()
    }

    func pauseJob() {
        guard let job = currentJob, activeRequestId == job.request else { return }
        if case .uncertain = job.stage { return }
        // The job is safely checkpointed (and any remote PDF interaction continues server-side).
        // End the iOS background task cleanly before clearing `activeTask` so iOS does not post
        // a misleading "Task Failed" notification while work is still pending/resumable.
        background.end(success: true)
        turnGeneration &+= 1
        activeTask?.cancel()
        activeTask = nil
        activeRequestId = nil
        resumePending = true
        progressText = nil
        turnState = .failed(GeminiFailure(message: "Progress saved. Resume when connected."))
    }

    public func resumeSavedWork() async {
        guard resumePending, !isOffline, !isBusy, !isAwaitingConfirmation else { return }
        await load()
    }

    func restore(_ job: GeminiJob, catalog: GeminiMCPCatalog) async throws {
        guard activeRequestId == nil, activeThreadId == job.thread,
              let key = try keychain.readGeminiAPIKey(), !key.isEmpty else { return }
        currentJob = job
        if let retryAt = job.retryAt, retryAt > Date() {
            resumePending = true
            turnState = .failed(GeminiFailure(message: "Waiting to retry at \(retryAt.formatted(date: .omitted, time: .standard))."))
            activeTask?.cancel()
            activeTask = Task { [weak self] in
                do { try await Task.sleep(for: .seconds(min(86400, max(0, retryAt.timeIntervalSinceNow)))) }
                catch { return }
                self?.activeTask = nil
                await self?.resumeSavedWork()
            }
            return
        }
        if resumePending { activeTask?.cancel(); activeTask = nil }
        resumePending = false
        turnGuidance = job.guidance
        if case .uncertain = job.stage {
            discardJob()
            turnState = .failed(GeminiFailure(
                message: "A tool was interrupted. Check the Vault before repeating that action.", isRetryable: false))
            return
        }
        if case .version(let material, let base, let refinement, let number) = job.stage {
            guard let item = previewsByMaterialId[material], !item.versions.contains(where: { $0.versionNumber == number }),
                  let index = item.versions.firstIndex(where: { $0.id == base }) else { discardJob(); return }
            previewsByMaterialId[material]?.displayedVersionIndex = index
            await appendPreviewVersion(materialId: material, refinementInstructions: refinement, recovering: job)
            return
        }
        guard let assistant = job.assistant else { discardJob(); return }
        activeRequestId = job.request
        turnState = .streaming
        let generation = advanceTurnGeneration()
        if let user = job.user, !messages.contains(where: { $0.id == user.id }) {
            do { try await chatDatabase.upsertMessage(user) }
            catch {
                if isCurrentTurn(generation) { pauseJob() }
                throw error
            }
            guard isCurrentTurn(generation) else { return }
            messages.append(user)
        }
        messages.removeAll { $0.id == assistant.id }
        messages.append(assistant)
        progressText = "Resuming saved work…"
        activeTask = Task { @MainActor in
            defer { if self.isCurrentTurn(generation) { self.activeTask = nil; self.progressText = nil } }
            switch job.stage {
            case .stream:
                await self.runToolLoop(
                    generation: generation, requestId: job.request, threadId: job.thread,
                    userMessage: nil, assistantMessageId: assistant.id, createdNewThread: false,
                    userMessagePersisted: true, apiKey: key, catalog: catalog, systemInstruction: job.system,
                    loopContents: job.contents, startRound: job.round, toolPolicy: job.policy, sentScopeKey: nil)
            case .tools(let calls, let responses):
                await self.continueBatchAndLoop(
                    generation: generation, requestId: job.request, remainingCalls: calls, collectedResponses: responses,
                    threadId: job.thread, assistantMessageId: assistant.id, apiKey: key, catalog: catalog,
                    systemInstruction: job.system, loopContents: job.contents, roundIndex: job.round, toolPolicy: job.policy)
            default: break
            }
        }
    }

    var classroomThread: Bool {
        messages.contains { message in
            message.text.localizedCaseInsensitiveContains("Unsorted Note") ||
            message.toolActivities.contains { activity in
                ["class", "student", "observation", "report", "unsorted", "roster", "milestone", "coverage", "photo_activit", "collation", "pulse", "planning_insights"]
                    .contains { activity.toolName.contains($0) }
            }
        }
    }

    /// Picks a fast, low-cost Flash model for standalone PDF code generation so heavy chat models
    /// do not burn expensive tokens writing ReportLab scripts. Falls back to `fallback` if no Flash
    /// model exists in the loaded catalog.
    func preferredPDFModel(fallback: String) -> String {
        if fallback.contains("flash") { return fallback }
        guard let catalog = preferences.catalog else {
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

    func makePDF(apiKey: String, brief: String, generation: UInt64) async throws -> Data {
        guard isCurrentTurn(generation), var job = currentJob else { throw CancellationError() }
        var pdfModel = preferredPDFModel(fallback: job.model)
        guard let live = transport as? URLSessionGeminiTransport else {
            return try await transport.generatePDF(apiKey: apiKey, model: pdfModel, brief: brief)
        }
        let supported = ["gemini-4-hydrogen", "gemini-4-neon", "gemini-4-carbon", "gemini-3.8-flash"]
        // Respect a previous standard-only choice or unsupported-model fallback on recovery.
        var useStoredPDF = supported.contains(pdfModel) && !classroomThread
            && (job.approvedBrief == nil || job.approvedBrief == brief)
        defer { if isCurrentTurn(generation) { progressText = nil } }
        let status: (String?) -> Void = { [weak self] text in
            guard let self, self.isCurrentTurn(generation) else { return }
            self.progressText = text ?? "Preparing PDF…"
        }
        status(nil)
        do {
            let pdfThinking = thinkingLevel.pdfValue
            var needsFallback = pdfStdoutFallbackModels.contains(pdfModel)
            if useStoredPDF, job.interaction == nil {
                do {
                    job.interaction = try await GeminiRetry.run(status: status, previousAttempts: job.attempts, schedule: recordDelay) {
                        try await live.startPDF(
                            apiKey: apiKey, model: pdfModel, brief: brief,
                            includeStdoutFallback: needsFallback, thinkingLevel: pdfThinking
                        )
                    }
                    job.attempts = 0
                    job.retryAt = nil
                    try await checkpoint(job)
                } catch GeminiTransportError.httpStatus(404, _) where pdfModel != job.model {
                    pdfModel = job.model
                    needsFallback = pdfStdoutFallbackModels.contains(pdfModel)
                    useStoredPDF = supported.contains(pdfModel) && !classroomThread
                        && (job.approvedBrief == nil || job.approvedBrief == brief)
                    if useStoredPDF {
                        job.interaction = try await GeminiRetry.run(status: status, previousAttempts: 0, schedule: recordDelay) {
                            try await live.startPDF(
                                apiKey: apiKey, model: pdfModel, brief: brief,
                                includeStdoutFallback: needsFallback, thinkingLevel: pdfThinking
                            )
                        }
                        job.attempts = 0
                        job.retryAt = nil
                        try await checkpoint(job)
                    }
                } catch GeminiTransportError.httpStatus(400, let detail)
                    where detail.localizedCaseInsensitiveContains("not support") {
                    job.approvedBrief = ""
                    try await checkpoint(job)
                }
            }
            let bytes: Data
            if let id = job.interaction {
                do {
                    bytes = try await pollStoredPDF(live: live, apiKey: apiKey, id: id, job: &job, status: status)
                } catch GeminiTransportError.decodingError(URLSessionGeminiTransport.interactionPDFMissingError) where !needsFallback {
                    pdfStdoutFallbackModels.insert(pdfModel)
                    job.interaction = try await GeminiRetry.run(status: status, previousAttempts: 0, schedule: recordDelay) {
                        try await live.startPDF(
                            apiKey: apiKey, model: pdfModel, brief: brief,
                            includeStdoutFallback: true, thinkingLevel: pdfThinking
                        )
                    }
                    job.attempts = 0
                    job.retryAt = nil
                    try await checkpoint(job)
                    guard let retryId = job.interaction else { throw CancellationError() }
                    bytes = try await pollStoredPDF(live: live, apiKey: apiKey, id: retryId, job: &job, status: status)
                }
            } else {
                do {
                    bytes = try await GeminiRetry.run(status: status, previousAttempts: job.attempts, schedule: recordDelay) {
                        try await live.generatePDF(apiKey: apiKey, model: pdfModel, brief: brief, thinkingLevel: pdfThinking)
                    }
                } catch GeminiTransportError.httpStatus(404, _) where pdfModel != job.model {
                    pdfModel = job.model
                    bytes = try await GeminiRetry.run(status: status, previousAttempts: 0, schedule: recordDelay) {
                        try await live.generatePDF(apiKey: apiKey, model: pdfModel, brief: brief, thinkingLevel: pdfThinking)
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
            if isCurrentTurn(generation), GeminiRetry.transient(error) {
                pauseJob()
                throw CancellationError()
            }
            throw error
        }
    }

    private func pollStoredPDF(
        live: URLSessionGeminiTransport,
        apiKey: String,
        id: String,
        job: inout GeminiJob,
        status: @escaping (String?) -> Void
    ) async throws -> Data {
        var result: Data?
        for poll in 0..<180 {
            progressText = "Gemini is preparing your PDF. You can lock your phone."
            background.heartbeat()
            result = try await GeminiRetry.run(status: status, previousAttempts: job.attempts, schedule: recordDelay) {
                try await live.readPDF(apiKey: apiKey, id: id)
            }
            if currentJob?.retryAt != nil {
                job.retryAt = nil
                job.attempts = 0
                try await checkpoint(job)
            }
            if result != nil { break }
            try await Task.sleep(for: .seconds(poll < 3 ? 5 : 10))
        }
        guard let result else { throw URLError(.timedOut) }
        return result
    }
}
