import CubbyClient
import Foundation
import os

extension GeminiStore {
    // MARK: - Turn Generation Helpers

    func advanceTurnGeneration() -> UInt64 {
        turnGeneration &+= 1
        let generation = turnGeneration
        background.begin { [weak self] in
            guard let self, self.isCurrentTurn(generation) else { return }
            self.pauseJob()
        }
        return generation
    }

    func isCurrentTurn(_ generation: UInt64) -> Bool {
        generation == turnGeneration
    }

    // MARK: - Core Turn Execution Engine

    func runInitialTurn(
        generation: UInt64,
        requestId: String,
        trimmedPrompt: String,
        attachments: [ComposerImageAttachment],
        apiKey: String
    ) async {
        defer {
            if isCurrentTurn(generation) {
                activeTask = nil
                provisionalTurn = nil
                if case .failed = turnState { restorePendingDraft() }
            }
        }

        let catalog: GeminiMCPCatalog
        do {
            try await chatDatabase.initialize()
            await ensureVaultIdLoaded()
            guard isCurrentTurn(generation) else { return }
            if let cached = cachedCatalog {
                catalog = cached
            } else {
                let loaded = try await GeminiMCPHost.loadCatalog(client: client)
                guard isCurrentTurn(generation) else { return }
                cachedCatalog = loaded
                catalog = loaded
            }
        } catch {
            guard isCurrentTurn(generation) else { return }
            turnState = .failed(
                GeminiFailure(
                    message: "Failed to initialize local Gemini tools: \(error.localizedDescription)",
                    isOffline: false,
                    isRetryable: true,
                    isUnauthorized: false
                )
            )
            return
        }

        // Refresh attached Planning Context locally before Send (never reattaching removed context,
        // never substituting missing Slots/files, preserving typed instructions).
        var sentContextSnapshot: PlanningContextSnapshot? = nil
        var sentClassPulseSnapshot: PlanningClassPulseSnapshot? = nil
        var selectedFileAttachments: [GeminiAttachment] = []
        let sentScopeKey: String? = (activeThreadId == nil) ? currentScope.storageKey : nil
        let usedShortcut = (activeThreadId == nil) ? activeShortcut : nil

        if activeThreadId == nil {
            await refreshAvailableClassPulse()
            guard isCurrentTurn(generation) else { return }
            if includeClassPulse, let pulse = availableClassPulse {
                sentClassPulseSnapshot = pulse
            }
        }

        if activeThreadId == nil,
            case .lesson(let lessonId, let slotOrigin) = currentScope,
            !isContextRemoved
        {
            let previousUnavailableNotice = unavailableSourceNotice
            let assembly = await PlanningContextAssembler.assemble(
                client: client,
                vaultId: resolvedVaultId,
                lessonId: lessonId,
                slotOrigin: slotOrigin,
                selectedAssetIds: selectedContextAssetIds,
                previousFingerprint: lastDraftFingerprint,
                activeClassId: availableClassPulse?.classId
            )
            guard isCurrentTurn(generation) else { return }
            selectedContextAssetIds = assembly.validSelectedAssetIds
            unavailableSourceNotice = assembly.unavailableNotice
            if assembly.didUpdateSinceDraft {
                contextUpdateNotice = PlanningContextAssembler.updatedDraftNotice
            }
            if let snapshot = assembly.snapshot?.withSelectedAssetIds(assembly.validSelectedAssetIds) {
                planningContext = snapshot
                lastDraftFingerprint = snapshot.contentFingerprint
                sentContextSnapshot = snapshot
                let fileResult = await PlanningContextAssembler.loadSelectedFileAttachments(from: snapshot)
                guard isCurrentTurn(generation) else { return }
                selectedFileAttachments = fileResult.attachments
                if !fileResult.missingTitles.isEmpty {
                    let msg = "Selected file unavailable and could not be attached: \(fileResult.missingTitles.joined(separator: ", "))."
                    unavailableSourceNotice = [unavailableSourceNotice, msg]
                        .compactMap { $0 }
                        .joined(separator: " ")
                }
            } else {
                planningContext = nil
            }

            // If a Lesson, Slot, or selected file became newly unavailable right at Send time,
            // pause before sending so the teacher sees what can no longer be included with their
            // draft preserved intact (never substituting another Slot or file).
            if let newNotice = unavailableSourceNotice, newNotice != previousUnavailableNotice {
                restorePendingDraft()
                activeRequestId = nil
                turnState = .idle
                return
            }
        }

        let createdNewThread: Bool
        let threadId: String
        if let existingId = activeThreadId {
            threadId = existingId
            createdNewThread = false
        } else {
            let title = GeminiPromptPolicy.deriveThreadTitle(
                prompt: trimmedPrompt,
                fallbackAttachmentName: attachments.first?.displayName,
                context: sentContextSnapshot,
                shortcut: usedShortcut
            )
            do {
                let thread = try await chatDatabase.createThread(title: title)
                guard isCurrentTurn(generation) else {
                    try? await chatDatabase.deleteThread(threadId: thread.id)
                    return
                }
                threadId = thread.id
                preferences.byThread[threadId] = modelName
                setAudience(draftAudience, for: threadId)
                activeThreadId = thread.id
                createdNewThread = true
            } catch {
                guard isCurrentTurn(generation) else { return }
                turnState = .failed(
                    GeminiFailure(
                        message: "Failed to create local chat thread: \(error.localizedDescription)",
                        isOffline: false,
                        isRetryable: true,
                        isUnauthorized: false
                    )
                )
                return
            }
        }

        // Snapshot prior conversation history BEFORE appending the new turn, omitting duplicate
        // Planning Context / Class Pulse blocks that match the current turn's snapshots.
        let activeContextText = sentContextSnapshot?.formattedPromptContext()
        let activeClassPulseText = sentClassPulseSnapshot?.formattedPromptContext()
        var loopContents = Self.buildHistoryContents(
            from: messages,
            activeContextText: activeContextText,
            activeClassPulseText: activeClassPulseText
        )

        var userParts: [GeminiMessagePart] = []
        if let activeContextText {
            userParts.append(.text(activeContextText))
        }
        if let activeClassPulseText {
            userParts.append(.text(activeClassPulseText))
        }
        if let usedShortcut {
            // Keep per-turn shortcut guidance in the user turn rather than mutating
            // `systemInstruction` so Gemini's implicit prompt cache stays warm across turns.
            userParts.append(.text(usedShortcut.formatGuidance))
        }
        if !trimmedPrompt.isEmpty {
            userParts.append(.text(trimmedPrompt))
        }
        for fileAttachment in selectedFileAttachments {
            userParts.append(.inlineData(fileAttachment))
        }
        for attachment in attachments {
            userParts.append(.inlineData(attachment.transportAttachment))
        }
        Self.appendTurnCoalescing(
            GeminiContentTurn(role: .user, parts: userParts),
            into: &loopContents
        )

        let userMessage = GeminiChatMessage(
            threadId: threadId,
            role: .user,
            text: trimmedPrompt,
            createdAt: Date(),
            attachments: attachments.map(\.metadata),
            sentContext: sentContextSnapshot,
            sentClassPulse: sentClassPulseSnapshot
        )
        let assistantMessage = GeminiChatMessage(
            threadId: threadId,
            role: .model,
            text: "",
            createdAt: Date().addingTimeInterval(0.001)
        )

        provisionalTurn = (userMessage.id, assistantMessage.id, createdNewThread ? threadId : nil)
        messages.append(userMessage)
        messages.append(assistantMessage)

        // Keep systemInstruction byte-stable across turns and tool rounds for prompt caching.
        turnGuidance = preferences.instructions(for: audience)
        let systemInstruction = GeminiMCPHost.augmentedSystemInstruction(
            from: client,
            preferLocalHTMLPDF: preferLocalHTMLPDF
        ) + "\n\n" + turnGuidance

        let sourceLessonId = sentContextSnapshot?.lessonId
            ?? messages.first(where: { $0.sentContext != nil })?.sentContext?.lessonId
        var knownAssetTitles: [String: String] = [:]
        if let ctx = sentContextSnapshot ?? messages.first(where: { $0.sentContext != nil })?.sentContext {
            for asset in ctx.allAssets {
                knownAssetTitles[asset.id] = asset.title
            }
        }
        let toolPolicy = GeminiPromptPolicy.evaluateIntent(
            prompt: trimmedPrompt,
            sourceLessonId: sourceLessonId,
            knownAssetTitlesById: knownAssetTitles
        )
        enabledToolGroups.formUnion(
            GeminiToolGroup.inferred(
                from: trimmedPrompt,
                hasSlotContext: sentContextSnapshot?.slot != nil,
                isClassroomThread: classroomThread,
                explicitSaveRequested: toolPolicy.explicitSaveRequested || toolPolicy.explicitAttachRequested
            )
        )

        await runToolLoop(
            generation: generation,
            requestId: requestId,
            threadId: threadId,
            userMessage: userMessage,
            assistantMessageId: assistantMessage.id,
            createdNewThread: createdNewThread,
            userMessagePersisted: false,
            apiKey: apiKey,
            catalog: catalog,
            systemInstruction: systemInstruction,
            loopContents: loopContents,
            startRound: 0,
            toolPolicy: toolPolicy,
            sentScopeKey: sentScopeKey
        )
    }

    func resumeAfterConfirmation(
        generation: UInt64,
        context: PausedToolBatchContext
    ) async {
        defer {
            if isCurrentTurn(generation) {
                activeTask = nil
            }
        }

        var responses = context.completedResponses
        let outcomeResult = await executeSingleToolCall(
            generation: generation,
            threadId: context.threadId,
            call: context.pendingCall,
            descriptor: context.pendingDescriptor,
            apiKey: context.apiKey,
            assistantMessageId: context.assistantMessageId,
            toolPolicy: context.toolPolicy
        )

        guard isCurrentTurn(generation) else { return }

        switch outcomeResult {
        case .cancelled:
            await persistMessage(id: context.assistantMessageId)
            await refreshThreadList()
            if isCurrentTurn(generation) {
                turnState = .idle
            }
            return
        case .completed(let responsePart):
            responses.append(responsePart)
        }

        await continueBatchAndLoop(
            generation: generation,
            requestId: context.requestId,
            remainingCalls: context.remainingCalls,
            collectedResponses: responses,
            threadId: context.threadId,
            assistantMessageId: context.assistantMessageId,
            apiKey: context.apiKey,
            catalog: context.catalog,
            systemInstruction: context.systemInstruction,
            loopContents: context.loopContents,
            roundIndex: context.roundIndex,
            toolPolicy: context.toolPolicy
        )
    }

    private func commitUserMessage(
        _ message: GeminiChatMessage,
        createdNewThread: Bool,
        sentScopeKey: String?
    ) async {
        provisionalTurn = nil
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        if createdNewThread {
            await savePreferences()
            if let sentScopeKey {
                draftSaveTask?.cancel()
                try? await chatDatabase.deleteDraft(vaultId: resolvedVaultId, scopeKey: sentScopeKey)
                activeShortcut = nil
            }
        }
        try? await chatDatabase.upsertMessage(message)
    }

    func runToolLoop(
        generation: UInt64,
        requestId: String,
        threadId: String,
        userMessage: GeminiChatMessage?,
        assistantMessageId: String,
        createdNewThread: Bool,
        userMessagePersisted: Bool,
        apiKey: String,
        catalog: GeminiMCPCatalog,
        systemInstruction: String,
        loopContents: [GeminiContentTurn],
        startRound: Int,
        toolPolicy: GeminiToolExecutionPolicy,
        sentScopeKey: String?
    ) async {
        var contents = loopContents
        var round = startRound
        var hasPersistedUserMessage = userMessagePersisted

        while round < maxToolRounds {
            if Task.isCancelled || !isCurrentTurn(generation) {
                await finalizeCancelledTurn(
                    generation: generation,
                    assistantMessageId: assistantMessageId,
                    userMessage: hasPersistedUserMessage ? nil : userMessage,
                    createdNewThread: createdNewThread,
                    threadId: threadId
                )
                return
            }

            turnState = .streaming

            let request = GeminiStreamRequest(
                apiKey: apiKey,
                model: currentJob?.model ?? modelName,
                systemInstruction: systemInstruction,
                contents: contents,
                tools: catalog.geminiDeclarations(enabledGroups: enabledToolGroups),
                thinkingLevel: thinkingLevel.generateContentValue
            )

            var roundText = ""
            var functionCalls: [GeminiFunctionCall] = []
            var receivedAnyEvent = false

            do {
                let snapshot = GeminiJob(
                    request: requestId, thread: threadId, model: request.model, guidance: turnGuidance,
                    stage: .stream, user: userMessage ?? currentJob?.user,
                    assistant: messages.first { $0.id == assistantMessageId }, system: systemInstruction,
                    contents: contents, round: round, policy: toolPolicy,
                    attempts: currentJob?.round == round ? currentJob?.attempts ?? 0 : 0)
                try await checkpoint(snapshot)
                background.advance(to: .thinking)
                let receive: @MainActor () async throws -> Void = {
                    roundText = ""
                    functionCalls = []
                    receivedAnyEvent = false
                    if let index = self.messages.firstIndex(where: { $0.id == assistantMessageId }) {
                        self.messages[index].text = snapshot.assistant?.text ?? ""
                    }
                    let stream = self.transport.streamGenerateContent(request)
                    for try await event in stream {
                        if Task.isCancelled || !self.isCurrentTurn(generation) {
                            throw CancellationError()
                        }
                        receivedAnyEvent = true

                        if !hasPersistedUserMessage, let userMessage {
                            hasPersistedUserMessage = true
                            await self.commitUserMessage(
                                userMessage,
                                createdNewThread: createdNewThread,
                                sentScopeKey: sentScopeKey
                            )
                            guard self.isCurrentTurn(generation) else { return }
                        }

                        switch event {
                        case .textDelta(let delta):
                            roundText += delta
                            self.appendAssistantText(delta, toMessageId: assistantMessageId)
                        case .functionCall(let call):
                            functionCalls.append(call)
                        case .completed:
                            break
                        }
                    }
                    try Task.checkCancellation()
                }
                if transport is URLSessionGeminiTransport {
                    try await GeminiRetry.run(status: { text in
                        if self.isCurrentTurn(generation) { self.progressText = text }
                    }, previousAttempts: snapshot.attempts, schedule: recordDelay, operation: receive)
                } else {
                    try await receive()
                }
            } catch is CancellationError {
                await finalizeCancelledTurn(
                    generation: generation,
                    assistantMessageId: assistantMessageId,
                    userMessage: hasPersistedUserMessage ? nil : userMessage,
                    createdNewThread: createdNewThread,
                    threadId: threadId
                )
                return
            } catch GeminiTransportError.cancelled {
                await finalizeCancelledTurn(
                    generation: generation,
                    assistantMessageId: assistantMessageId,
                    userMessage: hasPersistedUserMessage ? nil : userMessage,
                    createdNewThread: createdNewThread,
                    threadId: threadId
                )
                return
            } catch {
                guard isCurrentTurn(generation) else { return }
                if transport is URLSessionGeminiTransport, GeminiRetry.transient(error) {
                    pauseJob()
                    return
                }
                discardJob()
                if case GeminiTransportError.httpStatus(let code, let message) = error,
                    (code == 404 && (message.localizedCaseInsensitiveContains(request.model)
                        || message.localizedCaseInsensitiveContains("model not found")))
                    || (code == 400 && message.localizedCaseInsensitiveContains("function calling is not supported"))
                {
                    preferences.catalog = availableModels.filter { $0 != request.model }
                    await savePreferences()
                    guard isCurrentTurn(generation) else { return }
                }
                var failure = mapErrorToFailure(error)
                CubbyLog.gemini.error(
                    "Gemini turn failed offline=\(failure.isOffline, privacy: .public) message=\(failure.message, privacy: .public)"
                )

                // If failure happened before any stream event on the initial request, roll back
                // uncommitted bubbles/thread and keep the teacher's exact draft intact!
                if !receivedAnyEvent && !hasPersistedUserMessage {
                    if let userMessage {
                        messages.removeAll(where: { $0.id == userMessage.id })
                    }
                    messages.removeAll(where: { $0.id == assistantMessageId })
                    if createdNewThread {
                        try? await chatDatabase.deleteThread(threadId: threadId)
                        preferences.forgetThread(threadId)
                        if isCurrentTurn(generation) {
                            // Preserve clean New Chat state (never hijack an older thread!).
                            activeThreadId = nil
                        }
                    }
                } else {
                    await persistMessage(id: assistantMessageId)
                    await refreshThreadList()
                    guard isCurrentTurn(generation) else { return }

                    if failure.isRetryable && !receivedAnyEvent {
                        // Mid-turn round failed cleanly before emitting partial text: save exact
                        // resumable loop context so tapping Retry continues cleanly!
                        retryableLoopContext = RetryableLoopContext(
                            requestId: requestId,
                            threadId: threadId,
                            assistantMessageId: assistantMessageId,
                            apiKey: apiKey,
                            catalog: catalog,
                            systemInstruction: systemInstruction,
                            loopContents: contents,
                            roundIndex: round,
                            toolPolicy: toolPolicy
                        )
                    } else if failure.isRetryable {
                        // Partial text already arrived in this round; do not expose a dead Retry button.
                        retryableLoopContext = nil
                        failure = GeminiFailure(
                            message: failure.message,
                            isOffline: failure.isOffline,
                            isRetryable: false,
                            isUnauthorized: failure.isUnauthorized
                        )
                    }
                }

                guard isCurrentTurn(generation) else { return }
                if lastRetryablePrompt != nil && !failure.isUnauthorized && !failure.isRetryable {
                    failure = GeminiFailure(message: failure.message, isOffline: failure.isOffline,
                                            isRetryable: true, isUnauthorized: false)
                }
                turnState = .failed(failure)
                return
            }

            guard isCurrentTurn(generation) else { return }

            if !hasPersistedUserMessage, let userMessage {
                hasPersistedUserMessage = true
                await commitUserMessage(
                    userMessage,
                    createdNewThread: createdNewThread,
                    sentScopeKey: sentScopeKey
                )
                guard isCurrentTurn(generation) else { return }
            }

            // If no function calls were requested, the assistant turn is complete!
            if functionCalls.isEmpty {
                await persistMessage(id: assistantMessageId)
                await refreshThreadList()
                if isCurrentTurn(generation) {
                    finishJob()
                    turnState = .idle
                    emitCompletionBannerIfHidden(threadId: threadId, requestId: requestId)
                    activeRequestId = nil
                }
                return
            }

            // Append model turn containing its requested function calls (and any preamble text).
            var modelParts: [GeminiMessagePart] = []
            if !roundText.isEmpty {
                modelParts.append(.text(roundText))
            }
            for call in functionCalls {
                modelParts.append(.functionCall(call))
            }
            contents.append(GeminiContentTurn(role: .model, parts: modelParts))

            // Process tool calls sequentially, pausing immediately on any destructive tool!
            let batchOutcome = await processToolCallBatch(
                generation: generation,
                requestId: requestId,
                calls: functionCalls,
                initialResponses: [],
                threadId: threadId,
                assistantMessageId: assistantMessageId,
                apiKey: apiKey,
                catalog: catalog,
                systemInstruction: systemInstruction,
                loopContents: contents,
                roundIndex: round,
                toolPolicy: toolPolicy
            )

            guard isCurrentTurn(generation) else { return }

            switch batchOutcome {
            case .pausedForConfirmation:
                await persistMessage(id: assistantMessageId, removeIfEmpty: false)
                await refreshThreadList()
                return
            case .cancelled:
                await persistMessage(id: assistantMessageId)
                await refreshThreadList()
                if isCurrentTurn(generation) {
                    turnState = .idle
                }
                return
            case .completed(let responseParts):
                if let completionText = Self.standalonePDFCompletionText(
                    for: functionCalls,
                    responses: responseParts,
                    allowHTMLShortcut: preferLocalHTMLPDF && round == 0
                ) {
                    if let idx = messages.firstIndex(where: { $0.id == assistantMessageId }),
                        messages[idx].text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    {
                        appendAssistantText(completionText, toMessageId: assistantMessageId)
                    }
                    await persistMessage(id: assistantMessageId)
                    await refreshThreadList()
                    if isCurrentTurn(generation) {
                        finishJob()
                        turnState = .idle
                        emitCompletionBannerIfHidden(threadId: threadId, requestId: requestId)
                        activeRequestId = nil
                    }
                    return
                }
                contents = Self.strippingInlineData(from: contents)
                contents.append(GeminiContentTurn(role: .tool, parts: responseParts))
                round += 1
            }
        }

        guard isCurrentTurn(generation) else { return }

        // Bounded loop safeguard reached.
        appendAssistantText(
            "\n\nStopped after \(maxToolRounds) tool steps to keep things responsive.",
            toMessageId: assistantMessageId
        )
        await persistMessage(id: assistantMessageId)
        await refreshThreadList()
        if isCurrentTurn(generation) {
            finishJob()
            turnState = .idle
            emitCompletionBannerIfHidden(threadId: threadId, requestId: requestId)
            activeRequestId = nil
        }
    }

    func continueBatchAndLoop(
        generation: UInt64,
        requestId: String,
        remainingCalls: [GeminiFunctionCall],
        collectedResponses: [GeminiMessagePart],
        threadId: String,
        assistantMessageId: String,
        apiKey: String,
        catalog: GeminiMCPCatalog,
        systemInstruction: String,
        loopContents: [GeminiContentTurn],
        roundIndex: Int,
        toolPolicy: GeminiToolExecutionPolicy
    ) async {
        let batchOutcome = await processToolCallBatch(
            generation: generation,
            requestId: requestId,
            calls: remainingCalls,
            initialResponses: collectedResponses,
            threadId: threadId,
            assistantMessageId: assistantMessageId,
            apiKey: apiKey,
            catalog: catalog,
            systemInstruction: systemInstruction,
            loopContents: loopContents,
            roundIndex: roundIndex,
            toolPolicy: toolPolicy
        )

        guard isCurrentTurn(generation) else { return }

        switch batchOutcome {
        case .pausedForConfirmation:
            await persistMessage(id: assistantMessageId, removeIfEmpty: false)
            await refreshThreadList()
            return
        case .cancelled:
            await persistMessage(id: assistantMessageId)
            await refreshThreadList()
            if isCurrentTurn(generation) {
                turnState = .idle
            }
            return
        case .completed(let responseParts):
            if let completionText = Self.standalonePDFCompletionText(
                for: remainingCalls,
                responses: responseParts,
                allowHTMLShortcut: preferLocalHTMLPDF && roundIndex == 0
            ) {
                if let idx = messages.firstIndex(where: { $0.id == assistantMessageId }),
                    messages[idx].text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                    appendAssistantText(completionText, toMessageId: assistantMessageId)
                }
                await persistMessage(id: assistantMessageId)
                await refreshThreadList()
                if isCurrentTurn(generation) {
                    finishJob()
                    turnState = .idle
                    emitCompletionBannerIfHidden(threadId: threadId, requestId: requestId)
                    activeRequestId = nil
                }
                return
            }
            var nextContents = Self.strippingInlineData(from: loopContents)
            nextContents.append(GeminiContentTurn(role: .tool, parts: responseParts))
            await runToolLoop(
                generation: generation,
                requestId: requestId,
                threadId: threadId,
                userMessage: nil,
                assistantMessageId: assistantMessageId,
                createdNewThread: false,
                userMessagePersisted: true,
                apiKey: apiKey,
                catalog: catalog,
                systemInstruction: systemInstruction,
                loopContents: nextContents,
                startRound: roundIndex + 1,
                toolPolicy: toolPolicy,
                sentScopeKey: nil
            )
        }
    }

    private enum ToolBatchOutcome {
        case completed([GeminiMessagePart])
        case pausedForConfirmation
        case cancelled
    }

    private enum SingleToolOutcome {
        case completed(GeminiMessagePart)
        case cancelled
    }

    private func processToolCallBatch(
        generation: UInt64,
        requestId: String,
        calls: [GeminiFunctionCall],
        initialResponses: [GeminiMessagePart],
        threadId: String,
        assistantMessageId: String,
        apiKey: String,
        catalog: GeminiMCPCatalog,
        systemInstruction: String,
        loopContents: [GeminiContentTurn],
        roundIndex: Int,
        toolPolicy: GeminiToolExecutionPolicy
    ) async -> ToolBatchOutcome {
        var responses = initialResponses

        for index in calls.indices {
            if Task.isCancelled || !isCurrentTurn(generation) {
                return .cancelled
            }

            let call = calls[index]
            guard var job = currentJob else { return .cancelled }
            if case .stream = job.stage {
                job.attempts = 0
                job.retryAt = nil
            }
            job.stage = .tools(Array(calls[index...]), responses)
            job.contents = loopContents
            job.round = roundIndex
            job.assistant = messages.first { $0.id == assistantMessageId }
            if call.name == GeminiMCPHost.generatePDFToolName, job.previewID == nil {
                job.previewID = UUID().uuidString
            }
            do {
                try await checkpoint(job)
            } catch {
                if isCurrentTurn(generation) {
                    cancelCurrentTurn()
                    turnState = .failed(GeminiFailure(message: "Could not save progress. Check device storage.", isRetryable: false))
                }
                return .cancelled
            }
            let decision = GeminiMCPHost.evaluateSafety(for: call, in: catalog)

            switch decision {
            case .unknownTool(let unknownName):
                // Fail-closed: NEVER call mcpCallToolJSON for unknown or desktop-only tools!
                CubbyLog.gemini.notice(
                    "Blocked unknown or disallowed MCP tool name=\(unknownName, privacy: .public)"
                )
                let activity = ToolActivitySummary(
                    toolName: unknownName,
                    displayLabel: "Blocked \(GeminiMCPHost.humanLabel(for: unknownName))",
                    durationMilliseconds: 0,
                    succeeded: false,
                    errorSummary: "Tool '\(unknownName)' is not available in embedded mobile mode."
                )
                appendToolActivity(activity, toMessageId: assistantMessageId)
                responses.append(
                    .functionResponse(
                        GeminiFunctionResponse(
                            id: call.id,
                            name: unknownName,
                            responseJSON: Self.encodeErrorJSON(
                                "Tool is not available in embedded mobile mode."
                            )
                        )
                    )
                )

            case .requiresConfirmation(let descriptor):
                // HARD PAUSE: never execute destructive or print-submit tools without explicit confirmation!
                let pending = await GeminiMCPHost.buildPendingToolCall(
                    call: call,
                    descriptor: descriptor,
                    client: client,
                    loopContents: loopContents
                )
                guard isCurrentTurn(generation) else { return .cancelled }

                let remaining = Array(calls.dropFirst(index + 1))
                pausedContext = PausedToolBatchContext(
                    requestId: requestId,
                    threadId: threadId,
                    assistantMessageId: assistantMessageId,
                    apiKey: apiKey,
                    catalog: catalog,
                    systemInstruction: systemInstruction,
                    roundIndex: roundIndex,
                    loopContents: loopContents,
                    pendingCall: call,
                    pendingDescriptor: descriptor,
                    remainingCalls: remaining,
                    completedResponses: responses,
                    toolPolicy: toolPolicy
                )
                background.end(success: true)
                turnState = .awaitingConfirmation(pending)
                emitConfirmationBannerIfHidden(
                    threadId: threadId,
                    requestId: requestId,
                    pending: pending
                )
                CubbyLog.gemini.notice(
                    "Paused for user confirmation tool=\(descriptor.name, privacy: .public) items=\(pending.affectedItems.count, privacy: .public)"
                )
                return .pausedForConfirmation

            case .autoExecute(let descriptor):
                let result = await executeSingleToolCall(
                    generation: generation,
                    threadId: threadId,
                    call: call,
                    descriptor: descriptor,
                    apiKey: apiKey,
                    assistantMessageId: assistantMessageId,
                    toolPolicy: toolPolicy
                )
                switch result {
                case .cancelled:
                    return .cancelled
                case .completed(let part):
                    responses.append(part)
                    currentJob?.attempts = 0
                    currentJob?.retryAt = nil
                    currentJob?.interaction = nil
                    currentJob?.approvedBrief = nil
                    currentJob?.previewID = nil
                }
            }
        }

        return .completed(responses)
    }

    private func executeSingleToolCall(
        generation: UInt64,
        threadId: String,
        call: GeminiFunctionCall,
        descriptor: GeminiMCPToolDescriptor,
        apiKey: String,
        assistantMessageId: String,
        toolPolicy: GeminiToolExecutionPolicy
    ) async -> SingleToolOutcome {
        guard isCurrentTurn(generation) else { return .cancelled }

        let label = GeminiMCPHost.humanLabel(for: descriptor.name)
        let runningPill = ToolActivitySummary(
            toolName: descriptor.name,
            displayLabel: label,
            durationMilliseconds: 0,
            succeeded: true
        )
        turnState = .executingTool(runningPill)
        background.advance(to: descriptor.name == GeminiMCPHost.generatePDFToolName ? .generating : .vault)

        let clock = ContinuousClock()
        let start = clock.now

        do {
            try Task.checkCancellation()
            // Read-only calls can restart. PDF generation marks the boundary after retrieving
            // the bytes, immediately before control returns to the Vault-writing host.
            if descriptor.name != GeminiMCPHost.generatePDFToolName,
                descriptor.name != GeminiMCPHost.enableToolGroupToolName,
                (!descriptor.readOnlyHint || descriptor.isNativeTool || descriptor.destructiveHint),
                var job = currentJob {
                job.stage = .uncertain(descriptor.name)
                do { try await checkpoint(job) }
                catch {
                    if isCurrentTurn(generation) { cancelCurrentTurn() }
                    return .cancelled
                }
            }
            if descriptor.name == GeminiMCPHost.enableToolGroupToolName {
                let requestedGroups = GeminiMCPHost.parseEnabledToolGroups(argumentsJSON: call.argumentsJSON)
                enabledToolGroups.formUnion(requestedGroups)
            }
            let outcome = try await GeminiMCPHost.executeTool(
                call: call,
                descriptor: descriptor,
                client: client,
                pdfRenderer: pdfRenderer,
                policy: toolPolicy,
                generatePDF: { [pdfGuidance = preferences.pdfGuidance(for: audience)] brief in
                    try await self.makePDF(apiKey: apiKey, brief: brief + "\n\n" + pdfGuidance, generation: generation)
                }
            )
            guard isCurrentTurn(generation) else { return .cancelled }

            let elapsed = clock.now - start
            let ms = Int(
                (elapsed.components.seconds * 1000)
                    + (elapsed.components.attoseconds / 1_000_000_000_000_000)
            )

            let finalLabel = outcome.activityLabelOverride ?? label
            let completedPill = ToolActivitySummary(
                toolName: descriptor.name,
                displayLabel: finalLabel,
                durationMilliseconds: ms,
                succeeded: outcome.succeeded,
                errorSummary: outcome.errorSummary
            )
            appendToolActivity(completedPill, toMessageId: assistantMessageId)
            if !outcome.resultCards.isEmpty {
                appendResultCards(outcome.resultCards, toMessageId: assistantMessageId)
            }
            if let generatedPreview = outcome.generatedPreview {
                let material = try await storeGeneratedPreview(
                    generatedPreview,
                    threadId: threadId,
                    messageId: assistantMessageId,
                    sourceLessonId: toolPolicy.sourceLessonId
                )
                guard isCurrentTurn(generation) else { return .cancelled }
                appendPreviewMaterialId(material.id, toMessageId: assistantMessageId)
                activeTurnCreatedPreviewTitle = generatedPreview.title
                activeTurnCreatedPreviewMaterialId = material.id
            }
            if descriptor.name == GeminiMCPHost.generatePDFToolName, outcome.succeeded {
                GeminiBackground.notify()
            }
            if outcome.didMutateVault && outcome.succeeded {
                onVaultDidMutate?()
            }

            CubbyLog.gemini.info(
                "Executed MCP tool name=\(descriptor.name, privacy: .public) ok=\(outcome.succeeded, privacy: .public) ms=\(ms, privacy: .public)"
            )

            return .completed(
                .functionResponse(
                    GeminiFunctionResponse(
                        id: call.id,
                        name: descriptor.name,
                        responseJSON: Self.compactToolResponseJSON(outcome.responseJSON)
                    )
                )
            )
        } catch is CancellationError {
            return .cancelled
        } catch PdfRendererError.cancelled {
            return .cancelled
        } catch {
            guard isCurrentTurn(generation) else { return .cancelled }

            let elapsed = clock.now - start
            let ms = Int(
                (elapsed.components.seconds * 1000)
                    + (elapsed.components.attoseconds / 1_000_000_000_000_000)
            )
            let failedPill = ToolActivitySummary(
                toolName: descriptor.name,
                displayLabel: label,
                durationMilliseconds: ms,
                succeeded: false,
                errorSummary: error.localizedDescription
            )
            appendToolActivity(failedPill, toMessageId: assistantMessageId)
            return .completed(
                .functionResponse(
                    GeminiFunctionResponse(
                        id: call.id,
                        name: descriptor.name,
                        responseJSON: Self.encodeErrorJSON(error.localizedDescription)
                    )
                )
            )
        }
    }

    private func finalizeCancelledTurn(
        generation: UInt64,
        assistantMessageId: String,
        userMessage: GeminiChatMessage?,
        createdNewThread: Bool,
        threadId: String
    ) async {
        // If another turn or thread switch already superseded this cancelled turn, clean up only
        // an orphan DB thread if we created it and NEVER touch live store state!
        guard isCurrentTurn(generation) else {
            if userMessage != nil && createdNewThread && currentJob?.thread != threadId {
                try? await chatDatabase.deleteThread(threadId: threadId)
                preferences.forgetThread(threadId)
            }
            return
        }

        if let userMessage {
            messages.removeAll(where: { $0.id == userMessage.id })
            if createdNewThread {
                try? await chatDatabase.deleteThread(threadId: threadId)
                preferences.forgetThread(threadId)
                if isCurrentTurn(generation) {
                    activeThreadId = nil
                }
            }
        }
        await persistMessage(id: assistantMessageId)
        await refreshThreadList()
        if isCurrentTurn(generation) {
            turnState = .idle
        }
    }

    private func mapErrorToFailure(_ error: Error) -> GeminiFailure {
        if let transportError = error as? GeminiTransportError {
            switch transportError {
            case .offline:
                return GeminiFailure(
                    message: "You're offline. Your prompt is saved—tap Retry when connected.",
                    isOffline: true,
                    isRetryable: true,
                    isUnauthorized: false
                )
            case .unauthorized:
                return GeminiFailure(
                    message: "Gemini rejected your API key. Update it in Keychain settings.",
                    isOffline: false,
                    isRetryable: false,
                    isUnauthorized: true
                )
            case .rateLimited:
                return GeminiFailure(
                    message: "Gemini is temporarily rate-limited. Wait a moment and tap Retry.",
                    isOffline: false,
                    isRetryable: true,
                    isUnauthorized: false
                )
            case .httpStatus(let code, let detail):
                let formatted = code == 0 ? detail : "Gemini error (\(code)): \(detail)"
                return GeminiFailure(
                    message: formatted,
                    isOffline: false,
                    isRetryable: code >= 500,
                    isUnauthorized: false
                )
            case .decodingError(let detail):
                return GeminiFailure(
                    message: "Could not read Gemini's response: \(detail)",
                    isOffline: false,
                    isRetryable: true,
                    isUnauthorized: false
                )
            case .cancelled:
                return GeminiFailure(
                    message: "Cancelled.",
                    isOffline: false,
                    isRetryable: true,
                    isUnauthorized: false
                )
            }
        }

        if let urlError = error as? URLError {
            let mapped = URLSessionGeminiTransport.mapURLError(urlError)
            return mapErrorToFailure(mapped)
        }

        return GeminiFailure(
            message: error.localizedDescription,
            isOffline: false,
            isRetryable: true,
            isUnauthorized: false
        )
    }
}
