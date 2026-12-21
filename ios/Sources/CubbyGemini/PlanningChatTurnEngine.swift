import CubbyClient
import Foundation
import Observation
import os

/// Provisional uncommitted UI state for the initial round of a turn before any stream event arrives.
nonisolated struct ProvisionalTurn: Equatable, Sendable {
    let userMessageId: String
    let assistantMessageId: String
    let createdThreadId: String?
}

/// Immutable per-turn execution configuration threaded across the tool loop and confirmation pause,
/// eliminating 12–14 parameter method signatures.
struct TurnExecutionContext {
    let generation: UInt64
    let requestId: String
    let threadId: String
    let assistantMessageId: String
    let apiKey: String
    let catalog: GeminiMCPCatalog
    let systemInstruction: String
    let toolPolicy: GeminiToolExecutionPolicy
}

/// Uncommitted initial user-turn state that commits on the first received Gemini event
/// (or rolls back cleanly on offline/cancellation failure before any output arrives).
struct InitialTurnCommitState {
    let userMessage: GeminiChatMessage
    let createdNewThread: Bool
    let sentScopeKey: String?
}

/// Internal state preserved while the turn state machine is paused at `.awaitingConfirmation`.
struct PausedToolBatchContext {
    let execution: TurnExecutionContext
    let roundIndex: Int
    let loopContents: [GeminiContentTurn]
    let pendingCall: GeminiFunctionCall
    let pendingDescriptor: GeminiMCPToolDescriptor
    let remainingCalls: [GeminiFunctionCall]
    let completedResponses: [GeminiMessagePart]
}

/// Internal state preserved when a mid-turn round fails cleanly before emitting partial text,
/// so tapping Retry resumes that exact round without duplicating messages or earlier tool calls.
struct RetryableLoopContext {
    let execution: TurnExecutionContext
    let loopContents: [GeminiContentTurn]
    let roundIndex: Int
}

/// Closed turn-execution state machine owned by `PlanningChatTurnEngine`.
///
/// Replaces the 7 parallel mutable properties previously spread across `GeminiStore` so invalid
/// combinations (such as `.awaitingConfirmation` without a batch context, or `resumePending`
/// without a checkpointed `GeminiJob`) are unrepresentable at compile time.
@MainActor
enum PlanningChatTurnLifecycle {
    struct RunningTurn {
        enum Phase: Equatable {
            case streaming
            case executingTool(ToolActivitySummary)
        }

        let generation: UInt64
        let requestId: String
        var phase: Phase
        var progressText: String?
        var job: GeminiJob?
        var provisional: ProvisionalTurn?
        var createdPreviewTitle: String?
        var createdPreviewMaterialId: String?
        var task: Task<Void, Never>?
    }

    struct PausedConfirmation {
        let pending: PendingToolCall
        let context: PausedToolBatchContext
        let job: GeminiJob?
    }

    struct PausedResumableTurn {
        let job: GeminiJob
        let failure: GeminiFailure
        var scheduledResumeTask: Task<Void, Never>?
    }

    struct FailedTurn {
        let failure: GeminiFailure
        let retryableLoop: RetryableLoopContext?
    }

    case idle
    case running(RunningTurn)
    case awaitingConfirmation(PausedConfirmation)
    case pausedResumable(PausedResumableTurn)
    case failed(FailedTurn)
}

/// Context prepared by `GeminiStore` right before an initial turn creates or appends to a thread.
enum InitialTurnPreparation {
    struct Ready {
        let sentContext: PlanningContextSnapshot?
        let sentClassPulse: PlanningClassPulseSnapshot?
        let selectedFileAttachments: [GeminiAttachment]
        let sentScopeKey: String?
        let usedShortcut: PlanningShortcut?
    }

    case ready(Ready)
    /// A Lesson, Slot, or selected file became newly unavailable right at Send time.
    case abortedUnavailableSource
}

/// Narrow `@MainActor` host bridge through which `PlanningChatTurnEngine` projects UI state
/// mutations back to `GeminiStore` without retain cycles.
@MainActor
protocol PlanningChatTurnHost: AnyObject {
    var resolvedVaultId: String { get }
    var activeThreadId: String? { get set }
    var messages: [GeminiChatMessage] { get set }
    var threads: [GeminiChatThread] { get set }
    var previewsByMaterialId: [String: TemporaryPreviewMaterial] { get set }
    var preferences: GeminiModelPreferences { get set }
    var modelName: String { get }
    var availableModels: [String] { get }
    var thinkingLevel: GeminiThinkingLevel { get }
    var preferLocalHTMLPDF: Bool { get }
    var audience: GeminiAudience { get }
    var draftAudience: GeminiAudience { get }
    var enabledToolGroups: Set<GeminiToolGroup> { get set }
    var cachedCatalog: GeminiMCPCatalog? { get set }
    var isOffline: Bool { get }
    var hasConfiguredAPIKey: Bool { get set }
    var lastRetryablePrompt: String? { get set }
    var lastRetryAttachments: [ComposerImageAttachment] { get set }
    var restoredDraft: Bool { get }

    func ensureVaultIdLoaded() async
    func prepareInitialTurnContext(
        isCurrentTurn: @escaping @MainActor () -> Bool
    ) async -> InitialTurnPreparation
    func commitUserMessage(
        _ message: GeminiChatMessage,
        createdNewThread: Bool,
        sentScopeKey: String?
    ) async
    func restorePendingDraft()
    func offerPendingRetry()
    func savePreferences() async
    func setAudience(_ selection: GeminiAudience, for threadId: String)
    func appendAssistantText(_ delta: String, toMessageId id: String)
    func appendToolActivity(_ summary: ToolActivitySummary, toMessageId id: String)
    func appendResultCards(_ cards: [GeminiResultCard], toMessageId id: String)
    func appendPreviewMaterialId(_ materialId: String, toMessageId id: String)
    func persistMessage(id: String, removeIfEmpty: Bool) async
    func refreshThreadList() async
    func storeGeneratedPreview(
        _ draft: GeneratedPreviewDraft,
        materialId: String,
        threadId: String,
        messageId: String,
        sourceLessonId: String?
    ) async throws -> TemporaryPreviewMaterial
    func emitCompletionBannerIfHidden(
        threadId: String,
        requestId: String,
        previewTitle: String?,
        previewMaterialId: String?
    )
    func emitConfirmationBannerIfHidden(
        threadId: String,
        requestId: String,
        pending: PendingToolCall
    )
    func clearBannerIfMatching(requestId: String)
    func notifyVaultDidMutate()
    func triggerResumeReload() async
    func refreshRecentMaterials() async
}

/// Deep `@MainActor` turn execution & recovery engine for Planning Chat (`ADR-0016`, `ADR-0018`, `ADR-0021`).
///
/// Owns the closed `PlanningChatTurnLifecycle` state machine, checkpoint persistence, tool-batch
/// execution, fail-closed destructive confirmation gating, cooperative cancellation, and ADR-0021
/// resumable background PDF orchestration strictly over the `GeminiTransport` protocol seam.
@MainActor
@Observable
final class PlanningChatTurnEngine {
    private(set) var lifecycle: PlanningChatTurnLifecycle = .idle

    let client: CubbyClient
    let transport: any GeminiTransport
    let keychain: any KeychainStore
    let pdfRenderer: any PdfRendererPort
    let chatDatabase: GeminiChatDatabase
    let previewStorage: TemporaryPreviewStorage
    let maxToolRounds: Int
    let retryPolicy: GeminiRetryPolicy

    weak var host: (any PlanningChatTurnHost)?

    var background: GeminiBackground
    var turnGuidance = ""
    private(set) var turnGeneration: UInt64 = 0
    private(set) var cancelledRequestIds: Set<String> = []
    /// Models whose `v1beta/interactions` code execution did not emit native `application/pdf`
    /// file parts in this session, so subsequent PDF calls include the compressed stdout fallback
    /// on the first try instead of paying for a retry.
    var pdfStdoutFallbackModels: Set<String> = []

    init(
        client: CubbyClient,
        transport: any GeminiTransport,
        keychain: any KeychainStore,
        pdfRenderer: any PdfRendererPort,
        chatDatabase: GeminiChatDatabase,
        previewStorage: TemporaryPreviewStorage,
        maxToolRounds: Int,
        retryPolicy: GeminiRetryPolicy = .live,
        background: GeminiBackground = GeminiBackground()
    ) {
        self.client = client
        self.transport = transport
        self.keychain = keychain
        self.pdfRenderer = pdfRenderer
        self.chatDatabase = chatDatabase
        self.previewStorage = previewStorage
        self.maxToolRounds = max(1, maxToolRounds)
        self.retryPolicy = retryPolicy
        self.background = background
    }

    // MARK: - Projected State for GeminiStore & Views

    var turnState: GeminiTurnState {
        switch lifecycle {
        case .idle:
            .idle
        case .running(let active):
            switch active.phase {
            case .streaming:
                .streaming
            case .executingTool(let summary):
                .executingTool(summary)
            }
        case .awaitingConfirmation(let paused):
            .awaitingConfirmation(paused.pending)
        case .pausedResumable(let paused):
            .failed(paused.failure)
        case .failed(let failed):
            .failed(failed.failure)
        }
    }

    var progressText: String? {
        if case .running(let active) = lifecycle {
            return active.progressText
        }
        return nil
    }

    var isBusy: Bool {
        if case .running = lifecycle { return true }
        return false
    }

    var isAwaitingConfirmation: Bool {
        if case .awaitingConfirmation = lifecycle { return true }
        return false
    }

    var isResumePending: Bool {
        if case .pausedResumable = lifecycle { return true }
        return false
    }

    var hasActiveRequest: Bool {
        switch lifecycle {
        case .running, .awaitingConfirmation, .pausedResumable:
            true
        case .idle, .failed:
            false
        }
    }

    var activeJob: GeminiJob? {
        switch lifecycle {
        case .running(let active): active.job
        case .awaitingConfirmation(let paused): paused.job
        case .pausedResumable(let paused): paused.job
        case .idle, .failed: nil
        }
    }

    var activeRequestId: String? {
        switch lifecycle {
        case .running(let active): active.requestId
        case .awaitingConfirmation(let paused): paused.context.execution.requestId
        case .pausedResumable(let paused): paused.job.request
        case .idle, .failed: nil
        }
    }

    func isRequestCancelled(_ requestId: String) -> Bool {
        cancelledRequestIds.contains(requestId)
    }

    func isAwaitingConfirmation(threadId: String, requestId: String) -> Bool {
        guard case .awaitingConfirmation(let paused) = lifecycle else { return false }
        return paused.context.execution.threadId == threadId
            && paused.context.execution.requestId == requestId
    }

    /// Awaits any currently running turn or recovery task to completion (useful for deterministic tests).
    func waitForActiveTurn() async {
        while true {
            switch lifecycle {
            case .running(let active):
                guard let task = active.task else { return }
                await task.value
            case .pausedResumable(let paused):
                guard let task = paused.scheduledResumeTask else { return }
                await task.value
            case .idle, .awaitingConfirmation, .failed:
                return
            }
        }
    }

    // MARK: - Turn Generation & Lifecycle Transitions

    func isCurrentTurn(_ generation: UInt64) -> Bool {
        generation == turnGeneration
    }

    func beginRunningTurn(
        requestId: String,
        initialPhase: PlanningChatTurnLifecycle.RunningTurn.Phase,
        initialJob: GeminiJob? = nil,
        progressText: String? = nil
    ) -> UInt64 {
        cancelScheduledResumeIfNeeded()
        turnGeneration &+= 1
        let generation = turnGeneration
        background.begin { [weak self] in
            self?.pauseActiveJob(ifGeneration: generation)
        }
        lifecycle = .running(
            PlanningChatTurnLifecycle.RunningTurn(
                generation: generation,
                requestId: requestId,
                phase: initialPhase,
                progressText: progressText,
                job: initialJob,
                provisional: nil,
                createdPreviewTitle: nil,
                createdPreviewMaterialId: nil,
                task: nil
            )
        )
        return generation
    }

    func attachTask(_ task: Task<Void, Never>, forGeneration generation: UInt64) {
        updateRunningTurn(generation: generation) { $0.task = task }
    }

    func updateRunningTurn(
        generation: UInt64,
        _ mutate: (inout PlanningChatTurnLifecycle.RunningTurn) -> Void
    ) {
        guard isCurrentTurn(generation), case .running(var active) = lifecycle else { return }
        mutate(&active)
        lifecycle = .running(active)
    }

    func setRunningPhase(
        _ phase: PlanningChatTurnLifecycle.RunningTurn.Phase,
        generation: UInt64
    ) {
        updateRunningTurn(generation: generation) { $0.phase = phase }
    }

    func setProgressText(_ text: String?, generation: UInt64) {
        updateRunningTurn(generation: generation) { $0.progressText = text }
    }

    func finishTaskCleanupIfStillRunning(generation: UInt64) {
        guard isCurrentTurn(generation), case .running = lifecycle else { return }
        background.end(success: false)
        lifecycle = .idle
    }

    func setIdleAfterCompletion(generation: UInt64, emitBannerForThreadId threadId: String? = nil) {
        guard isCurrentTurn(generation) else { return }
        let requestId: String?
        let previewTitle: String?
        let previewMaterialId: String?
        if case .running(let active) = lifecycle {
            requestId = active.requestId
            previewTitle = active.createdPreviewTitle
            previewMaterialId = active.createdPreviewMaterialId
        } else {
            requestId = nil
            previewTitle = nil
            previewMaterialId = nil
        }
        finishActiveJob()
        lifecycle = .idle
        if let threadId, let requestId {
            host?.emitCompletionBannerIfHidden(
                threadId: threadId,
                requestId: requestId,
                previewTitle: previewTitle,
                previewMaterialId: previewMaterialId
            )
        }
    }

    func failRunningTurn(
        generation: UInt64,
        failure: GeminiFailure,
        retryableLoop: RetryableLoopContext? = nil
    ) {
        guard isCurrentTurn(generation) else { return }
        background.end(success: false)
        lifecycle = .failed(
            PlanningChatTurnLifecycle.FailedTurn(
                failure: failure,
                retryableLoop: retryableLoop
            )
        )
    }

    func failWithoutActiveTurn(_ failure: GeminiFailure) {
        cancelScheduledResumeIfNeeded()
        background.end(success: false)
        lifecycle = .failed(
            PlanningChatTurnLifecycle.FailedTurn(failure: failure, retryableLoop: nil)
        )
    }

    func offerPendingRetry(hasRetryablePrompt: Bool) {
        cancelScheduledResumeIfNeeded()
        if hasRetryablePrompt {
            lifecycle = .failed(
                PlanningChatTurnLifecycle.FailedTurn(
                    failure: GeminiFailure(message: "Ready to retry your previous message."),
                    retryableLoop: nil
                )
            )
        } else {
            lifecycle = .idle
        }
    }

    func dismissFailure() {
        switch lifecycle {
        case .pausedResumable:
            cancelCurrentTurn()
        case .failed:
            lifecycle = .idle
        case .idle, .running, .awaitingConfirmation:
            break
        }
    }

    func resetForNavigation() {
        cancelCurrentTurn(offerRetryOnEarlyStop: false)
        lifecycle = .idle
    }

    func transitionToIdle() {
        lifecycle = .idle
    }

    func advanceGenerationForPause() {
        turnGeneration &+= 1
    }

    func setActiveJob(_ job: GeminiJob?) {
        if case .running(var active) = lifecycle {
            active.job = job
            if job == nil {
                active.progressText = nil
            }
            lifecycle = .running(active)
        }
    }

    func clearScheduledResumeTaskIfPaused() {
        if case .pausedResumable(var current) = lifecycle {
            current.scheduledResumeTask = nil
            lifecycle = .pausedResumable(current)
        }
    }

    func transitionToPausedResumable(_ paused: PlanningChatTurnLifecycle.PausedResumableTurn) {
        cancelScheduledResumeIfNeeded()
        lifecycle = .pausedResumable(paused)
    }

    func cancelScheduledResumeIfNeeded() {
        if case .pausedResumable(let paused) = lifecycle {
            paused.scheduledResumeTask?.cancel()
        }
    }

    // MARK: - Turn Entry Points

    func startInitialTurn(
        trimmedPrompt: String,
        attachments: [ComposerImageAttachment],
        apiKey: String
    ) async {
        discardSavedJob()
        let requestId = UUID().uuidString
        let generation = beginRunningTurn(requestId: requestId, initialPhase: .streaming)
        let task = Task<Void, Never> { @MainActor [weak self] in
            await self?.runInitialTurn(
                generation: generation,
                requestId: requestId,
                trimmedPrompt: trimmedPrompt,
                attachments: attachments,
                apiKey: apiKey
            )
        }
        attachTask(task, forGeneration: generation)
        await task.value
    }

    func retryMidTurnLoopIfAvailable() async -> Bool {
        guard case .failed(let failed) = lifecycle,
            let loopCtx = failed.retryableLoop
        else {
            return false
        }
        let generation = beginRunningTurn(
            requestId: loopCtx.execution.requestId,
            initialPhase: .streaming
        )
        let execution = TurnExecutionContext(
            generation: generation,
            requestId: loopCtx.execution.requestId,
            threadId: loopCtx.execution.threadId,
            assistantMessageId: loopCtx.execution.assistantMessageId,
            apiKey: loopCtx.execution.apiKey,
            catalog: loopCtx.execution.catalog,
            systemInstruction: loopCtx.execution.systemInstruction,
            toolPolicy: loopCtx.execution.toolPolicy
        )
        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.finishTaskCleanupIfStillRunning(generation: generation) }
            await self.runToolLoop(
                context: execution,
                contents: loopCtx.loopContents,
                startRound: loopCtx.roundIndex,
                pendingUserCommit: nil
            )
        }
        attachTask(task, forGeneration: generation)
        await task.value
        return true
    }

    func confirmPendingToolCall() async {
        guard case .awaitingConfirmation(let paused) = lifecycle else { return }
        let context = paused.context
        host?.clearBannerIfMatching(requestId: context.execution.requestId)

        CubbyLog.gemini.notice(
            "User confirmed destructive MCP tool name=\(paused.pending.toolName, privacy: .public)"
        )

        let generation = beginRunningTurn(
            requestId: context.execution.requestId,
            initialPhase: .streaming,
            initialJob: paused.job
        )
        let refreshedExecution = TurnExecutionContext(
            generation: generation,
            requestId: context.execution.requestId,
            threadId: context.execution.threadId,
            assistantMessageId: context.execution.assistantMessageId,
            apiKey: context.execution.apiKey,
            catalog: context.execution.catalog,
            systemInstruction: context.execution.systemInstruction,
            toolPolicy: context.execution.toolPolicy
        )
        let refreshedContext = PausedToolBatchContext(
            execution: refreshedExecution,
            roundIndex: context.roundIndex,
            loopContents: context.loopContents,
            pendingCall: context.pendingCall,
            pendingDescriptor: context.pendingDescriptor,
            remainingCalls: context.remainingCalls,
            completedResponses: context.completedResponses
        )
        let task = Task<Void, Never> { @MainActor [weak self] in
            await self?.resumeAfterConfirmation(context: refreshedContext)
        }
        attachTask(task, forGeneration: generation)
        await task.value
    }

    func cancelPendingToolCall() async {
        guard case .awaitingConfirmation(let paused) = lifecycle else { return }
        let context = paused.context
        let pending = paused.pending

        discardSavedJob()
        cancelledRequestIds.insert(context.execution.requestId)
        host?.clearBannerIfMatching(requestId: context.execution.requestId)
        lifecycle = .idle

        CubbyLog.gemini.notice(
            "User cancelled destructive MCP tool name=\(pending.toolName, privacy: .public)"
        )

        let cancelledActivity = ToolActivitySummary(
            toolName: pending.toolName,
            displayLabel: "Cancelled \(GeminiMCPHost.humanLabel(for: pending.toolName))",
            durationMilliseconds: 0,
            succeeded: false,
            errorSummary: "User declined destructive action."
        )

        host?.appendToolActivity(cancelledActivity, toMessageId: context.execution.assistantMessageId)
        let cancellationSuffix: String
        switch pending.toolName {
        case "save_monthly_report_draft":
            cancellationSuffix = "Your manually edited draft was kept unchanged."
        case "update_class_teaching_pulse":
            cancellationSuffix = "Your manually edited Class Pulse was kept unchanged."
        default:
            cancellationSuffix = "No items were removed."
        }
        host?.appendAssistantText(
            "Cancelled: \(pending.actionTitle) \(cancellationSuffix)",
            toMessageId: context.execution.assistantMessageId
        )
        await host?.persistMessage(id: context.execution.assistantMessageId, removeIfEmpty: true)
        await host?.refreshThreadList()
    }

    /// Cooperatively cancels any in-flight turn, scheduled retry, or paused confirmation.
    func cancelCurrentTurn(offerRetryOnEarlyStop: Bool = true) {
        if let interactionId = activeJob?.interaction,
            let key = try? keychain.readGeminiAPIKey(),
            !key.isEmpty
        {
            let transport = self.transport
            Task { await transport.cancelBackgroundPDF(apiKey: key, interactionId: interactionId) }
        }

        let previous = lifecycle
        background.end(success: true)
        clearPersistedJobIfPresent()

        var stoppedBeforeReply = false
        switch previous {
        case .running(let active):
            cancelledRequestIds.insert(active.requestId)
            host?.clearBannerIfMatching(requestId: active.requestId)
            stoppedBeforeReply = (host?.lastRetryablePrompt != nil)
            if stoppedBeforeReply {
                host?.restorePendingDraft()
                if let provisional = active.provisional {
                    host?.messages.removeAll {
                        $0.id == provisional.userMessageId || $0.id == provisional.assistantMessageId
                    }
                    if host?.activeThreadId == provisional.createdThreadId {
                        host?.activeThreadId = nil
                    }
                }
            }
            turnGeneration &+= 1
            active.task?.cancel()

        case .awaitingConfirmation(let paused):
            cancelledRequestIds.insert(paused.context.execution.requestId)
            host?.clearBannerIfMatching(requestId: paused.context.execution.requestId)
            turnGeneration &+= 1

        case .pausedResumable(let paused):
            paused.scheduledResumeTask?.cancel()
            turnGeneration &+= 1

        case .failed:
            turnGeneration &+= 1

        case .idle:
            return
        }

        lifecycle = .idle
        if offerRetryOnEarlyStop && stoppedBeforeReply && host?.restoredDraft == false {
            host?.offerPendingRetry()
        }
    }

    // MARK: - Core Turn Execution

    private func runInitialTurn(
        generation: UInt64,
        requestId: String,
        trimmedPrompt: String,
        attachments: [ComposerImageAttachment],
        apiKey: String
    ) async {
        defer {
            if isCurrentTurn(generation) {
                updateRunningTurn(generation: generation) { $0.provisional = nil }
                if case .failed = lifecycle {
                    host?.restorePendingDraft()
                }
                finishTaskCleanupIfStillRunning(generation: generation)
            }
        }

        guard let host else { return }

        let catalog: GeminiMCPCatalog
        do {
            try await chatDatabase.initialize()
            await host.ensureVaultIdLoaded()
            guard isCurrentTurn(generation) else { return }
            if let cached = host.cachedCatalog {
                catalog = cached
            } else {
                let loaded = try await GeminiMCPHost.loadCatalog(client: client)
                guard isCurrentTurn(generation) else { return }
                host.cachedCatalog = loaded
                catalog = loaded
            }
        } catch {
            failRunningTurn(
                generation: generation,
                failure: GeminiFailure(
                    message: "Failed to initialize local Gemini tools: \(error.localizedDescription)",
                    isOffline: false,
                    isRetryable: true,
                    isUnauthorized: false
                )
            )
            return
        }

        let preparation = await host.prepareInitialTurnContext(
            isCurrentTurn: { [weak self] in self?.isCurrentTurn(generation) ?? false }
        )
        guard isCurrentTurn(generation) else { return }

        let prepared: InitialTurnPreparation.Ready
        switch preparation {
        case .abortedUnavailableSource:
            host.restorePendingDraft()
            background.end(success: true)
            lifecycle = .idle
            return
        case .ready(let ready):
            prepared = ready
        }

        let createdNewThread: Bool
        let threadId: String
        if let existingId = host.activeThreadId {
            threadId = existingId
            createdNewThread = false
        } else {
            let title = GeminiPromptPolicy.deriveThreadTitle(
                prompt: trimmedPrompt,
                fallbackAttachmentName: attachments.first?.displayName,
                context: prepared.sentContext,
                shortcut: prepared.usedShortcut
            )
            do {
                let thread = try await chatDatabase.createThread(title: title)
                guard isCurrentTurn(generation) else {
                    try? await chatDatabase.deleteThread(threadId: thread.id)
                    return
                }
                threadId = thread.id
                host.preferences.byThread[threadId] = host.modelName
                host.setAudience(host.draftAudience, for: threadId)
                host.activeThreadId = thread.id
                createdNewThread = true
            } catch {
                failRunningTurn(
                    generation: generation,
                    failure: GeminiFailure(
                        message: "Failed to create local chat thread: \(error.localizedDescription)",
                        isOffline: false,
                        isRetryable: true,
                        isUnauthorized: false
                    )
                )
                return
            }
        }

        let activeContextText = prepared.sentContext?.formattedPromptContext()
        let activeClassPulseText = prepared.sentClassPulse?.formattedPromptContext()
        var loopContents = GeminiStore.buildHistoryContents(
            from: host.messages,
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
        if let usedShortcut = prepared.usedShortcut {
            userParts.append(.text(usedShortcut.formatGuidance))
        }
        if !trimmedPrompt.isEmpty {
            userParts.append(.text(trimmedPrompt))
        }
        for fileAttachment in prepared.selectedFileAttachments {
            userParts.append(.inlineData(fileAttachment))
        }
        for attachment in attachments {
            userParts.append(.inlineData(attachment.transportAttachment))
        }
        GeminiStore.appendTurnCoalescing(
            GeminiContentTurn(role: .user, parts: userParts),
            into: &loopContents
        )

        let userMessage = GeminiChatMessage(
            threadId: threadId,
            role: .user,
            text: trimmedPrompt,
            createdAt: Date(),
            attachments: attachments.map(\.metadata),
            sentContext: prepared.sentContext,
            sentClassPulse: prepared.sentClassPulse
        )
        let assistantMessage = GeminiChatMessage(
            threadId: threadId,
            role: .model,
            text: "",
            createdAt: Date().addingTimeInterval(0.001)
        )

        updateRunningTurn(generation: generation) {
            $0.provisional = ProvisionalTurn(
                userMessageId: userMessage.id,
                assistantMessageId: assistantMessage.id,
                createdThreadId: createdNewThread ? threadId : nil
            )
        }
        host.messages.append(userMessage)
        host.messages.append(assistantMessage)

        turnGuidance = host.preferences.instructions(for: host.audience)
        let systemInstruction = GeminiMCPHost.augmentedSystemInstruction(
            from: client,
            preferLocalHTMLPDF: host.preferLocalHTMLPDF
        ) + "\n\n" + turnGuidance

        let sourceLessonId = prepared.sentContext?.lessonId
            ?? host.messages.first(where: { $0.sentContext != nil })?.sentContext?.lessonId
        var knownAssetTitles: [String: String] = [:]
        if let ctx = prepared.sentContext ?? host.messages.first(where: { $0.sentContext != nil })?.sentContext {
            for asset in ctx.allAssets {
                knownAssetTitles[asset.id] = asset.title
            }
        }
        let toolPolicy = GeminiPromptPolicy.evaluateIntent(
            prompt: trimmedPrompt,
            sourceLessonId: sourceLessonId,
            knownAssetTitlesById: knownAssetTitles
        )
        host.enabledToolGroups.formUnion(
            GeminiToolGroup.inferred(
                from: trimmedPrompt,
                hasSlotContext: prepared.sentContext?.slot != nil,
                isClassroomThread: isClassroomThread,
                explicitSaveRequested: toolPolicy.explicitSaveRequested || toolPolicy.explicitAttachRequested
            )
        )

        let execution = TurnExecutionContext(
            generation: generation,
            requestId: requestId,
            threadId: threadId,
            assistantMessageId: assistantMessage.id,
            apiKey: apiKey,
            catalog: catalog,
            systemInstruction: systemInstruction,
            toolPolicy: toolPolicy
        )
        let commitState = InitialTurnCommitState(
            userMessage: userMessage,
            createdNewThread: createdNewThread,
            sentScopeKey: prepared.sentScopeKey
        )

        await runToolLoop(
            context: execution,
            contents: loopContents,
            startRound: 0,
            pendingUserCommit: commitState
        )
    }

    private func resumeAfterConfirmation(context: PausedToolBatchContext) async {
        let generation = context.execution.generation
        defer { finishTaskCleanupIfStillRunning(generation: generation) }

        var responses = context.completedResponses
        let outcomeResult = await executeSingleToolCall(
            context: context.execution,
            call: context.pendingCall,
            descriptor: context.pendingDescriptor
        )

        guard isCurrentTurn(generation) else { return }

        switch outcomeResult {
        case .cancelled:
            await host?.persistMessage(id: context.execution.assistantMessageId, removeIfEmpty: true)
            await host?.refreshThreadList()
            if isCurrentTurn(generation) {
                background.end(success: true)
                lifecycle = .idle
            }
            return
        case .completed(let responsePart):
            responses.append(responsePart)
            resetCurrentJobToolRetryFields()
        }

        await continueBatchAndLoop(
            context: context.execution,
            remainingCalls: context.remainingCalls,
            collectedResponses: responses,
            loopContents: context.loopContents,
            roundIndex: context.roundIndex
        )
    }

    func runToolLoop(
        context: TurnExecutionContext,
        contents initialContents: [GeminiContentTurn],
        startRound: Int,
        pendingUserCommit: InitialTurnCommitState?
    ) async {
        guard let host else { return }
        var contents = initialContents
        var round = startRound
        var uncommittedUser = pendingUserCommit

        while round < maxToolRounds {
            if Task.isCancelled || !isCurrentTurn(context.generation) {
                await finalizeCancelledTurn(context: context, pendingUserCommit: uncommittedUser)
                return
            }

            setRunningPhase(.streaming, generation: context.generation)

            let request = GeminiStreamRequest(
                apiKey: context.apiKey,
                model: activeJob?.model ?? host.modelName,
                systemInstruction: context.systemInstruction,
                contents: contents,
                tools: context.catalog.geminiDeclarations(enabledGroups: host.enabledToolGroups),
                thinkingLevel: host.thinkingLevel.generateContentValue
            )

            var roundText = ""
            var functionCalls: [GeminiFunctionCall] = []
            var receivedAnyEvent = false

            do {
                let snapshot = GeminiJob(
                    request: context.requestId,
                    thread: context.threadId,
                    model: request.model,
                    guidance: turnGuidance,
                    stage: .stream,
                    user: uncommittedUser?.userMessage ?? activeJob?.user,
                    assistant: host.messages.first { $0.id == context.assistantMessageId },
                    system: context.systemInstruction,
                    contents: contents,
                    round: round,
                    policy: context.toolPolicy,
                    attempts: activeJob?.round == round ? activeJob?.attempts ?? 0 : 0
                )
                try await checkpoint(snapshot)
                background.advance(to: .thinking)

                let receive: @MainActor () async throws -> Void = {
                    roundText = ""
                    functionCalls = []
                    receivedAnyEvent = false
                    if let index = host.messages.firstIndex(where: { $0.id == context.assistantMessageId }) {
                        host.messages[index].text = snapshot.assistant?.text ?? ""
                    }
                    let stream = self.transport.streamGenerateContent(request)
                    for try await event in stream {
                        if Task.isCancelled || !self.isCurrentTurn(context.generation) {
                            throw CancellationError()
                        }
                        receivedAnyEvent = true

                        if let commit = uncommittedUser {
                            uncommittedUser = nil
                            self.updateRunningTurn(generation: context.generation) { $0.provisional = nil }
                            await host.commitUserMessage(
                                commit.userMessage,
                                createdNewThread: commit.createdNewThread,
                                sentScopeKey: commit.sentScopeKey
                            )
                            guard self.isCurrentTurn(context.generation) else { return }
                        }

                        switch event {
                        case .textDelta(let delta):
                            roundText += delta
                            host.appendAssistantText(delta, toMessageId: context.assistantMessageId)
                        case .functionCall(let call):
                            functionCalls.append(call)
                        case .completed:
                            break
                        }
                    }
                    try Task.checkCancellation()
                }

                try await GeminiRetry.run(
                    policy: retryPolicy,
                    status: { [weak self] text in
                        self?.setProgressText(text, generation: context.generation)
                    },
                    previousAttempts: snapshot.attempts,
                    schedule: recordRetryDelay,
                    operation: receive
                )
            } catch is CancellationError {
                await finalizeCancelledTurn(context: context, pendingUserCommit: uncommittedUser)
                return
            } catch GeminiTransportError.cancelled {
                await finalizeCancelledTurn(context: context, pendingUserCommit: uncommittedUser)
                return
            } catch {
                guard isCurrentTurn(context.generation) else { return }
                if retryPolicy.pausesOnTransientFailure, GeminiRetry.transient(error) {
                    pauseActiveJob(ifGeneration: context.generation)
                    return
                }
                discardSavedJob()
                if case GeminiTransportError.httpStatus(let code, let message) = error,
                    (code == 404 && (message.localizedCaseInsensitiveContains(request.model)
                        || message.localizedCaseInsensitiveContains("model not found")))
                    || (code == 400 && message.localizedCaseInsensitiveContains("function calling is not supported"))
                {
                    host.preferences.catalog = host.availableModels.filter { $0 != request.model }
                    await host.savePreferences()
                    guard isCurrentTurn(context.generation) else { return }
                }

                var failure = Self.mapErrorToFailure(error)
                CubbyLog.gemini.error(
                    "Gemini turn failed offline=\(failure.isOffline, privacy: .public) message=\(failure.message, privacy: .public)"
                )

                var retryableLoop: RetryableLoopContext? = nil
                if !receivedAnyEvent, let commit = uncommittedUser {
                    host.messages.removeAll(where: { $0.id == commit.userMessage.id })
                    host.messages.removeAll(where: { $0.id == context.assistantMessageId })
                    if commit.createdNewThread {
                        try? await chatDatabase.deleteThread(threadId: context.threadId)
                        host.preferences.forgetThread(context.threadId)
                        if isCurrentTurn(context.generation) {
                            host.activeThreadId = nil
                        }
                    }
                } else {
                    await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
                    await host.refreshThreadList()
                    guard isCurrentTurn(context.generation) else { return }

                    if failure.isRetryable && !receivedAnyEvent {
                        retryableLoop = RetryableLoopContext(
                            execution: context,
                            loopContents: contents,
                            roundIndex: round
                        )
                    } else if failure.isRetryable {
                        failure = GeminiFailure(
                            message: failure.message,
                            isOffline: failure.isOffline,
                            isRetryable: false,
                            isUnauthorized: failure.isUnauthorized
                        )
                    }
                }

                guard isCurrentTurn(context.generation) else { return }
                if host.lastRetryablePrompt != nil && !failure.isUnauthorized && !failure.isRetryable {
                    failure = GeminiFailure(
                        message: failure.message,
                        isOffline: failure.isOffline,
                        isRetryable: true,
                        isUnauthorized: false
                    )
                }
                failRunningTurn(
                    generation: context.generation,
                    failure: failure,
                    retryableLoop: retryableLoop
                )
                return
            }

            guard isCurrentTurn(context.generation) else { return }

            if let commit = uncommittedUser {
                uncommittedUser = nil
                updateRunningTurn(generation: context.generation) { $0.provisional = nil }
                await host.commitUserMessage(
                    commit.userMessage,
                    createdNewThread: commit.createdNewThread,
                    sentScopeKey: commit.sentScopeKey
                )
                guard isCurrentTurn(context.generation) else { return }
            }

            if functionCalls.isEmpty {
                await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
                await host.refreshThreadList()
                setIdleAfterCompletion(generation: context.generation, emitBannerForThreadId: context.threadId)
                return
            }

            var modelParts: [GeminiMessagePart] = []
            if !roundText.isEmpty {
                modelParts.append(.text(roundText))
            }
            for call in functionCalls {
                modelParts.append(.functionCall(call))
            }
            contents.append(GeminiContentTurn(role: .model, parts: modelParts))

            let batchOutcome = await processToolCallBatch(
                context: context,
                calls: functionCalls,
                initialResponses: [],
                loopContents: contents,
                roundIndex: round
            )

            guard isCurrentTurn(context.generation) else { return }

            switch batchOutcome {
            case .pausedForConfirmation:
                await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: false)
                await host.refreshThreadList()
                return
            case .cancelled:
                await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
                await host.refreshThreadList()
                if isCurrentTurn(context.generation) {
                    background.end(success: true)
                    lifecycle = .idle
                }
                return
            case .completed(let responseParts):
                if let completionText = GeminiStore.standalonePDFCompletionText(
                    for: functionCalls,
                    responses: responseParts,
                    allowHTMLShortcut: host.preferLocalHTMLPDF && round == 0
                ) {
                    if let idx = host.messages.firstIndex(where: { $0.id == context.assistantMessageId }),
                        host.messages[idx].text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    {
                        host.appendAssistantText(completionText, toMessageId: context.assistantMessageId)
                    }
                    await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
                    await host.refreshThreadList()
                    setIdleAfterCompletion(generation: context.generation, emitBannerForThreadId: context.threadId)
                    return
                }
                contents = GeminiStore.strippingInlineData(from: contents)
                contents.append(GeminiContentTurn(role: .tool, parts: responseParts))
                round += 1
            }
        }

        guard isCurrentTurn(context.generation) else { return }

        host.appendAssistantText(
            "\n\nStopped after \(maxToolRounds) tool steps to keep things responsive.",
            toMessageId: context.assistantMessageId
        )
        await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
        await host.refreshThreadList()
        setIdleAfterCompletion(generation: context.generation, emitBannerForThreadId: context.threadId)
    }

    func continueBatchAndLoop(
        context: TurnExecutionContext,
        remainingCalls: [GeminiFunctionCall],
        collectedResponses: [GeminiMessagePart],
        loopContents: [GeminiContentTurn],
        roundIndex: Int
    ) async {
        guard let host else { return }
        let batchOutcome = await processToolCallBatch(
            context: context,
            calls: remainingCalls,
            initialResponses: collectedResponses,
            loopContents: loopContents,
            roundIndex: roundIndex
        )

        guard isCurrentTurn(context.generation) else { return }

        switch batchOutcome {
        case .pausedForConfirmation:
            await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: false)
            await host.refreshThreadList()
            return
        case .cancelled:
            await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
            await host.refreshThreadList()
            if isCurrentTurn(context.generation) {
                background.end(success: true)
                lifecycle = .idle
            }
            return
        case .completed(let responseParts):
            if let completionText = GeminiStore.standalonePDFCompletionText(
                for: remainingCalls,
                responses: responseParts,
                allowHTMLShortcut: host.preferLocalHTMLPDF && roundIndex == 0
            ) {
                if let idx = host.messages.firstIndex(where: { $0.id == context.assistantMessageId }),
                    host.messages[idx].text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                    host.appendAssistantText(completionText, toMessageId: context.assistantMessageId)
                }
                await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
                await host.refreshThreadList()
                setIdleAfterCompletion(generation: context.generation, emitBannerForThreadId: context.threadId)
                return
            }
            var nextContents = GeminiStore.strippingInlineData(from: loopContents)
            nextContents.append(GeminiContentTurn(role: .tool, parts: responseParts))
            await runToolLoop(
                context: context,
                contents: nextContents,
                startRound: roundIndex + 1,
                pendingUserCommit: nil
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
        context: TurnExecutionContext,
        calls: [GeminiFunctionCall],
        initialResponses: [GeminiMessagePart],
        loopContents: [GeminiContentTurn],
        roundIndex: Int
    ) async -> ToolBatchOutcome {
        guard let host else { return .cancelled }
        var responses = initialResponses

        for index in calls.indices {
            if Task.isCancelled || !isCurrentTurn(context.generation) {
                return .cancelled
            }

            let call = calls[index]
            guard var job = activeJob else { return .cancelled }
            if case .stream = job.stage {
                job.attempts = 0
                job.retryAt = nil
            }
            job.stage = .tools(Array(calls[index...]), responses)
            job.contents = loopContents
            job.round = roundIndex
            job.assistant = host.messages.first { $0.id == context.assistantMessageId }
            if call.name == GeminiMCPHost.generatePDFToolName, job.previewID == nil {
                job.previewID = UUID().uuidString
            }
            do {
                try await checkpoint(job)
            } catch {
                if isCurrentTurn(context.generation) {
                    cancelCurrentTurn(offerRetryOnEarlyStop: false)
                    failWithoutActiveTurn(
                        GeminiFailure(
                            message: "Could not save progress. Check device storage.",
                            isRetryable: false
                        )
                    )
                }
                return .cancelled
            }

            let decision = GeminiMCPHost.evaluateSafety(for: call, in: context.catalog)

            switch decision {
            case .unknownTool(let unknownName):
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
                host.appendToolActivity(activity, toMessageId: context.assistantMessageId)
                responses.append(
                    .functionResponse(
                        GeminiFunctionResponse(
                            id: call.id,
                            name: unknownName,
                            responseJSON: GeminiStore.encodeErrorJSON(
                                "Tool is not available in embedded mobile mode."
                            )
                        )
                    )
                )

            case .requiresConfirmation(let descriptor):
                let pending = await GeminiMCPHost.buildPendingToolCall(
                    call: call,
                    descriptor: descriptor,
                    client: client,
                    loopContents: loopContents
                )
                guard isCurrentTurn(context.generation) else { return .cancelled }

                let remaining = Array(calls.dropFirst(index + 1))
                let pausedContext = PausedToolBatchContext(
                    execution: context,
                    roundIndex: roundIndex,
                    loopContents: loopContents,
                    pendingCall: call,
                    pendingDescriptor: descriptor,
                    remainingCalls: remaining,
                    completedResponses: responses
                )
                let preservedJob = activeJob
                background.end(success: true)
                lifecycle = .awaitingConfirmation(
                    PlanningChatTurnLifecycle.PausedConfirmation(
                        pending: pending,
                        context: pausedContext,
                        job: preservedJob
                    )
                )
                host.emitConfirmationBannerIfHidden(
                    threadId: context.threadId,
                    requestId: context.requestId,
                    pending: pending
                )
                CubbyLog.gemini.notice(
                    "Paused for user confirmation tool=\(descriptor.name, privacy: .public) items=\(pending.affectedItems.count, privacy: .public)"
                )
                return .pausedForConfirmation

            case .autoExecute(let descriptor):
                let result = await executeSingleToolCall(
                    context: context,
                    call: call,
                    descriptor: descriptor
                )
                switch result {
                case .cancelled:
                    return .cancelled
                case .completed(let part):
                    responses.append(part)
                    resetCurrentJobToolRetryFields()
                }
            }
        }

        return .completed(responses)
    }

    private func resetCurrentJobToolRetryFields() {
        guard case .running(var active) = lifecycle, var job = active.job else { return }
        job.attempts = 0
        job.retryAt = nil
        job.interaction = nil
        job.approvedBrief = nil
        job.previewID = nil
        active.job = job
        lifecycle = .running(active)
    }

    private func executeSingleToolCall(
        context: TurnExecutionContext,
        call: GeminiFunctionCall,
        descriptor: GeminiMCPToolDescriptor
    ) async -> SingleToolOutcome {
        guard let host, isCurrentTurn(context.generation) else { return .cancelled }

        let label = GeminiMCPHost.humanLabel(for: descriptor.name)
        let runningPill = ToolActivitySummary(
            toolName: descriptor.name,
            displayLabel: label,
            durationMilliseconds: 0,
            succeeded: true
        )
        setRunningPhase(.executingTool(runningPill), generation: context.generation)
        background.advance(to: descriptor.name == GeminiMCPHost.generatePDFToolName ? .generating : .vault)

        let clock = ContinuousClock()
        let start = clock.now

        do {
            try Task.checkCancellation()
            if descriptor.name != GeminiMCPHost.generatePDFToolName,
                descriptor.name != GeminiMCPHost.enableToolGroupToolName,
                (!descriptor.readOnlyHint || descriptor.isNativeTool || descriptor.destructiveHint),
                var job = activeJob
            {
                job.stage = .uncertain(descriptor.name)
                do {
                    try await checkpoint(job)
                } catch {
                    if isCurrentTurn(context.generation) {
                        cancelCurrentTurn(offerRetryOnEarlyStop: false)
                    }
                    return .cancelled
                }
            }
            if descriptor.name == GeminiMCPHost.enableToolGroupToolName {
                let requestedGroups = GeminiMCPHost.parseEnabledToolGroups(argumentsJSON: call.argumentsJSON)
                host.enabledToolGroups.formUnion(requestedGroups)
            }
            let pdfGuidance = host.preferences.pdfGuidance(for: host.audience)
            let outcome = try await GeminiMCPHost.executeTool(
                call: call,
                descriptor: descriptor,
                client: client,
                pdfRenderer: pdfRenderer,
                policy: context.toolPolicy,
                generatePDF: { [weak self] brief in
                    guard let self else { throw CancellationError() }
                    return try await self.generateResumablePDF(
                        apiKey: context.apiKey,
                        brief: brief + "\n\n" + pdfGuidance,
                        generation: context.generation
                    )
                }
            )
            guard isCurrentTurn(context.generation) else { return .cancelled }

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
            host.appendToolActivity(completedPill, toMessageId: context.assistantMessageId)
            if !outcome.resultCards.isEmpty {
                host.appendResultCards(outcome.resultCards, toMessageId: context.assistantMessageId)
            }
            if let generatedPreview = outcome.generatedPreview {
                let materialId = activeJob?.previewID ?? UUID().uuidString
                let material = try await host.storeGeneratedPreview(
                    generatedPreview,
                    materialId: materialId,
                    threadId: context.threadId,
                    messageId: context.assistantMessageId,
                    sourceLessonId: context.toolPolicy.sourceLessonId
                )
                guard isCurrentTurn(context.generation) else { return .cancelled }
                host.appendPreviewMaterialId(material.id, toMessageId: context.assistantMessageId)
                updateRunningTurn(generation: context.generation) {
                    $0.createdPreviewTitle = generatedPreview.title
                    $0.createdPreviewMaterialId = material.id
                }
            }
            if descriptor.name == GeminiMCPHost.generatePDFToolName, outcome.succeeded {
                GeminiBackground.notify()
            }
            if outcome.didMutateVault && outcome.succeeded {
                host.notifyVaultDidMutate()
            }

            CubbyLog.gemini.info(
                "Executed MCP tool name=\(descriptor.name, privacy: .public) ok=\(outcome.succeeded, privacy: .public) ms=\(ms, privacy: .public)"
            )

            return .completed(
                .functionResponse(
                    GeminiFunctionResponse(
                        id: call.id,
                        name: descriptor.name,
                        responseJSON: GeminiStore.compactToolResponseJSON(outcome.responseJSON)
                    )
                )
            )
        } catch is CancellationError {
            return .cancelled
        } catch PdfRendererError.cancelled {
            return .cancelled
        } catch {
            guard isCurrentTurn(context.generation) else { return .cancelled }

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
            host.appendToolActivity(failedPill, toMessageId: context.assistantMessageId)
            return .completed(
                .functionResponse(
                    GeminiFunctionResponse(
                        id: call.id,
                        name: descriptor.name,
                        responseJSON: GeminiStore.encodeErrorJSON(error.localizedDescription)
                    )
                )
            )
        }
    }

    // MARK: - Temporary Preview Version Regeneration & Refinement

    func runPreviewVersion(
        materialId: String,
        refinementInstructions: String?,
        recovering: GeminiJob? = nil,
        apiKey: String
    ) async {
        guard let host,
            let initialMaterial = host.previewsByMaterialId[materialId],
            let baseVersion = initialMaterial.displayedVersion
        else {
            return
        }

        let nextNumber =
            (initialMaterial.versions.map(\.versionNumber).max() ?? initialMaterial.versions.count) + 1
        let refinedFrom = refinementInstructions != nil ? baseVersion.versionNumber : nil

        let effectiveInstructions: String
        let effectiveMode: PreviewGenerationMode
        if let refinementInstructions {
            if baseVersion.generationMode == .htmlRender {
                effectiveInstructions = """
                    Refine the previous HTML A4 document (Version \(baseVersion.versionNumber)) as a clean A4 PDF.
                    Original HTML source:
                    \(baseVersion.instructions)

                    Requested changes:
                    \(refinementInstructions)
                    """
                effectiveMode = .directPDF
            } else {
                effectiveInstructions = """
                    \(baseVersion.instructions)

                    Refinement based on Version \(baseVersion.versionNumber):
                    \(refinementInstructions)
                    """
                effectiveMode = .directPDF
            }
        } else {
            effectiveInstructions = baseVersion.instructions
            effectiveMode = baseVersion.generationMode
        }

        let label = refinementInstructions == nil
            ? "Regenerating \(baseVersion.title)"
            : "Refining \(baseVersion.title)"
        let activity = ToolActivitySummary(
            toolName: effectiveMode == .directPDF
                ? GeminiMCPHost.generatePDFToolName
                : GeminiMCPHost.renderHTMLToPDFAssetToolName,
            displayLabel: label,
            durationMilliseconds: 0,
            succeeded: true
        )

        let requestId = recovering?.request ?? UUID().uuidString
        let generation = beginRunningTurn(
            requestId: requestId,
            initialPhase: .executingTool(activity),
            initialJob: recovering
        )
        background.advance(to: .generating)

        let task = Task { @MainActor [weak self] in
            guard let self, let host = self.host else { return }
            defer {
                if self.isCurrentTurn(generation) {
                    self.discardSavedJob()
                    self.finishTaskCleanupIfStillRunning(generation: generation)
                }
            }

            do {
                try Task.checkCancellation()
                let pdfData: Data
                switch effectiveMode {
                case .directPDF:
                    let guidance = recovering?.guidance ?? host.preferences.pdfGuidance(for: host.audience)
                    let brief = "\(baseVersion.title)\n\(effectiveInstructions)\n\n\(guidance)"
                    let job = recovering ?? GeminiJob(
                        request: requestId,
                        thread: initialMaterial.threadId,
                        model: host.modelName,
                        guidance: guidance,
                        stage: .version(
                            material: materialId,
                            base: baseVersion.id,
                            refinement: refinementInstructions,
                            number: nextNumber
                        )
                    )
                    try await self.checkpoint(job)
                    pdfData = try await self.generateResumablePDF(
                        apiKey: apiKey,
                        brief: brief,
                        generation: generation
                    )
                    try await GeminiPDF.validate(pdfData)
                case .htmlRender:
                    pdfData = try await self.pdfRenderer.renderHTMLToA4PDF(
                        html: effectiveInstructions,
                        baseURL: nil
                    )
                }

                try Task.checkCancellation()
                guard self.isCurrentTurn(generation) else { return }

                let written = try await self.previewStorage.writePreviewPDF(
                    data: pdfData,
                    threadId: initialMaterial.threadId,
                    materialId: initialMaterial.id,
                    versionNumber: nextNumber,
                    filename: baseVersion.filename
                )
                guard self.isCurrentTurn(generation) else { return }

                let newVersion = TemporaryPreviewVersion(
                    materialId: initialMaterial.id,
                    versionNumber: nextNumber,
                    refinedFromVersionNumber: refinedFrom,
                    title: baseVersion.title,
                    filename: baseVersion.filename,
                    relativeFilePath: written.relativePath,
                    localFilePath: written.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: effectiveInstructions,
                    generationMode: effectiveMode,
                    suggestedTags: baseVersion.suggestedTags,
                    notesMarkdown: baseVersion.notesMarkdown,
                    savedAssetId: nil,
                    suggestedTargetAssetId: baseVersion.savedAssetId ?? baseVersion.suggestedTargetAssetId,
                    attachedLessonIds: []
                )

                var updatedMaterial = host.previewsByMaterialId[materialId] ?? initialMaterial
                updatedMaterial.versions.append(newVersion)
                updatedMaterial.displayedVersionIndex = updatedMaterial.versions.count - 1
                try await self.chatDatabase.upsertPreviewMaterial(updatedMaterial)
                guard self.isCurrentTurn(generation) else { return }

                host.previewsByMaterialId[updatedMaterial.id] = updatedMaterial
                await host.refreshRecentMaterials()
                guard self.isCurrentTurn(generation) else { return }
                self.updateRunningTurn(generation: generation) {
                    $0.createdPreviewTitle = newVersion.title
                    $0.createdPreviewMaterialId = updatedMaterial.id
                }
                GeminiBackground.notify()
                self.setIdleAfterCompletion(
                    generation: generation,
                    emitBannerForThreadId: updatedMaterial.threadId
                )
            } catch is CancellationError {
                if self.isCurrentTurn(generation) {
                    self.background.end(success: true)
                    self.lifecycle = .idle
                }
            } catch GeminiTransportError.cancelled {
                if self.isCurrentTurn(generation) {
                    self.background.end(success: true)
                    self.lifecycle = .idle
                }
            } catch PdfRendererError.cancelled {
                if self.isCurrentTurn(generation) {
                    self.background.end(success: true)
                    self.lifecycle = .idle
                }
            } catch {
                guard self.isCurrentTurn(generation) else { return }
                CubbyLog.gemini.error(
                    "Failed generating new preview version: \(error.localizedDescription, privacy: .public)"
                )
                self.failRunningTurn(
                    generation: generation,
                    failure: GeminiFailure(
                        message: "Could not create a new version: \(error.localizedDescription)",
                        isOffline: false,
                        isRetryable: false,
                        isUnauthorized: false
                    )
                )
            }
        }

        attachTask(task, forGeneration: generation)
        if recovering == nil {
            await task.value
        }
    }

    // MARK: - Cancellation & Error Mapping Helpers

    private func finalizeCancelledTurn(
        context: TurnExecutionContext,
        pendingUserCommit: InitialTurnCommitState?
    ) async {
        guard let host else { return }
        guard isCurrentTurn(context.generation) else {
            if let commit = pendingUserCommit,
                commit.createdNewThread,
                activeJob?.thread != context.threadId
            {
                try? await chatDatabase.deleteThread(threadId: context.threadId)
                host.preferences.forgetThread(context.threadId)
            }
            return
        }

        if let commit = pendingUserCommit {
            host.messages.removeAll(where: { $0.id == commit.userMessage.id })
            if commit.createdNewThread {
                try? await chatDatabase.deleteThread(threadId: context.threadId)
                host.preferences.forgetThread(context.threadId)
                if isCurrentTurn(context.generation) {
                    host.activeThreadId = nil
                }
            }
        }
        await host.persistMessage(id: context.assistantMessageId, removeIfEmpty: true)
        await host.refreshThreadList()
        if isCurrentTurn(context.generation) {
            background.end(success: true)
            lifecycle = .idle
        }
    }

    nonisolated static func mapErrorToFailure(_ error: Error) -> GeminiFailure {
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
            return mapErrorToFailure(URLSessionGeminiTransport.mapURLError(urlError))
        }

        return GeminiFailure(
            message: error.localizedDescription,
            isOffline: false,
            isRetryable: true,
            isUnauthorized: false
        )
    }
}
