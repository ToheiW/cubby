import CryptoKit
import CubbyClient
import Foundation
import Observation
import os

/// Internal state preserved while the turn state machine is paused at `.awaitingConfirmation`.
private struct PausedToolBatchContext {
    let threadId: String
    let assistantMessageId: String
    let apiKey: String
    let catalog: GeminiMCPCatalog
    let systemInstruction: String
    let roundIndex: Int
    let loopContents: [GeminiContentTurn]
    let pendingCall: GeminiFunctionCall
    let pendingDescriptor: GeminiMCPToolDescriptor
    let remainingCalls: [GeminiFunctionCall]
    let completedResponses: [GeminiMessagePart]
}

/// Internal state preserved when a mid-turn round fails with a retryable error after prior rounds
/// or partial output have already committed, so tapping Retry resumes cleanly without duplicating
/// messages or re-running earlier tool calls.
private struct RetryableLoopContext {
    let threadId: String
    let assistantMessageId: String
    let apiKey: String
    let catalog: GeminiMCPCatalog
    let systemInstruction: String
    let loopContents: [GeminiContentTurn]
    let roundIndex: Int
}

/// `@MainActor` `@Observable` state machine driving the embedded Gemini co-planner (`ADR-0016`).
///
/// Coordinates:
/// - Keychain-backed Gemini API key setup without blocking offline browsing of other tabs
/// - Streaming Gemini SSE turns via `GeminiTransport` with cooperative `Task` cancellation
/// - In-process `McpMode::EmbeddedMobile` execution via `CubbyClient` + direct Gemini and local HTML PDF tools
/// - Fail-closed hard pause on any `destructiveHint == true` tool awaiting explicit user confirmation
/// - Local iPhone-only SQLite chat persistence strictly outside `vault.db`
/// - Typed navigation callbacks (`onNavigate`) for inline Cubby result cards and live Vault refresh (`onVaultDidMutate`)
@MainActor
@Observable
public final class GeminiStore {
    public private(set) var turnState: GeminiTurnState = .idle
    public private(set) var threads: [GeminiChatThread] = []
    public private(set) var activeThreadId: String?
    public private(set) var messages: [GeminiChatMessage] = []
    public private(set) var hasConfiguredAPIKey: Bool = false
    public private(set) var isLoaded: Bool = false
    public private(set) var lastRetryablePrompt: String?

    private var provisionalTurn: (user: String, assistant: String, newThread: String?)?
    private var restoredDraft = false
    public var draftText: String = "" {
        didSet { restoredDraft = false }
    }
    public var pendingAttachments: [ComposerImageAttachment] = [] {
        didSet { restoredDraft = false }
    }
    private let initialModel: String
    private var preferences = GeminiModelPreferences()
    private var draftAudience = GeminiAudience.auto
    private var turnGuidance = ""

    var audience: GeminiAudience {
        guard let activeThreadId else { return draftAudience }
        return preferences.audienceByThread?[activeThreadId].flatMap(GeminiAudience.init) ?? .auto
    }

    func selectAudience(_ selection: GeminiAudience) async {
        guard canChangeModel else { return }
        guard let activeThreadId else {
            draftAudience = selection
            return
        }
        setAudience(selection, for: activeThreadId)
        await savePreferences()
    }

    private func setAudience(_ selection: GeminiAudience, for id: String) {
        if preferences.audienceByThread == nil { preferences.audienceByThread = [:] }
        preferences.audienceByThread?[id] = selection == .auto ? nil : selection.rawValue
    }

    func guidance(for profile: GeminiAudience?) -> String {
        guard let profile else { return preferences.sharedGuidance ?? GeminiAudience.shared }
        return preferences.guidance(for: profile)
    }

    func saveGuidance(_ text: String, for profile: GeminiAudience?) async throws {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let suggested = profile?.suggested ?? GeminiAudience.shared
        let override = trimmed.isEmpty || trimmed == suggested ? nil : trimmed
        let previous = preferences
        if let profile {
            if preferences.audienceGuidance == nil { preferences.audienceGuidance = [:] }
            preferences.audienceGuidance?[profile.rawValue] = override
        } else {
            preferences.sharedGuidance = override
        }
        do {
            try await chatDatabase.saveModelPreferences(preferences)
        } catch {
            preferences.sharedGuidance = previous.sharedGuidance
            preferences.audienceGuidance = previous.audienceGuidance
            throw error
        }
    }
    public private(set) var refreshingModels = false
    public private(set) var modelNotice: String?
    public var modelName: String {
        if let activeThreadId { return preferences.byThread[activeThreadId] ?? initialModel }
        return preferences.lastSelected ?? initialModel
    }
    public private(set) var modelKeyRevision = 0
    public var availableModels: [String] {
        preferences.catalog ?? [modelName]
    }
    public var modelUnavailable: Bool { !availableModels.contains(modelName) }
    public var modelTitle: String { preferences.title(for: modelName) }
    public var canChangeModel: Bool {
        if case .awaitingConfirmation = turnState { return false }
        return isLoaded && !isBusy
    }
    public var onVaultDidMutate: (@MainActor () -> Void)?
    public var onNavigate: (@MainActor (GeminiResultDestination) -> Void)?

    private let client: CubbyClient
    private let transport: any GeminiTransport
    private let keychain: any KeychainStore
    private let pdfRenderer: any PdfRendererPort
    private let chatDatabase: GeminiChatDatabase
    private let maxToolRounds: Int

    private var cachedCatalog: GeminiMCPCatalog?
    private var activeTask: Task<Void, Never>?
    private var pausedContext: PausedToolBatchContext?
    private var retryableLoopContext: RetryableLoopContext?
    private var lastRetryAttachments: [ComposerImageAttachment] = []

    /// Monotonic generation counters guarding async turn teardown and thread loads against
    /// out-of-order completion or cancelled-task clobbering.
    private var turnGeneration: UInt64 = 0
    private var threadSelectionGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        transport: any GeminiTransport,
        keychain: any KeychainStore,
        pdfRenderer: any PdfRendererPort,
        chatDatabase: GeminiChatDatabase,
        modelName: String = GeminiDefaults.defaultModel,
        maxToolRounds: Int = GeminiDefaults.maxToolRounds,
        onVaultDidMutate: (@MainActor () -> Void)? = nil,
        onNavigate: (@MainActor (GeminiResultDestination) -> Void)? = nil
    ) {
        self.client = client
        self.transport = transport
        self.keychain = keychain
        self.pdfRenderer = pdfRenderer
        self.chatDatabase = chatDatabase
        self.initialModel = modelName
        self.maxToolRounds = max(1, maxToolRounds)
        self.onVaultDidMutate = onVaultDidMutate
        self.onNavigate = onNavigate
        self.refreshAPIKeyStatus()
    }

    public convenience init(
        client: CubbyClient,
        transport: any GeminiTransport = URLSessionGeminiTransport(),
        keychain: any KeychainStore = SecurityKeychainStore(),
        pdfRenderer: any PdfRendererPort = WebKitA4PdfRenderer(),
        storage: PrivateVaultStorage = .live(),
        modelName: String = GeminiDefaults.defaultModel,
        maxToolRounds: Int = GeminiDefaults.maxToolRounds,
        onVaultDidMutate: (@MainActor () -> Void)? = nil,
        onNavigate: (@MainActor (GeminiResultDestination) -> Void)? = nil
    ) throws {
        let chatDatabase = try GeminiChatDatabase(storage: storage)
        self.init(
            client: client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: chatDatabase,
            modelName: modelName,
            maxToolRounds: maxToolRounds,
            onVaultDidMutate: onVaultDidMutate,
            onNavigate: onNavigate
        )
    }

    // MARK: - Lifecycle & API Key Management

    public func load() async {
        refreshAPIKeyStatus()
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration

        do {
            try await chatDatabase.initialize()
            if !isLoaded {
                preferences = (try? await chatDatabase.loadModelPreferences()) ?? GeminiModelPreferences()
                validateCatalogKey()
            }
            let loadedThreads = try await chatDatabase.listThreads()
            guard selectionGen == threadSelectionGeneration else { return }
            self.threads = loadedThreads

            let targetThreadId: String?
            if let currentId = activeThreadId,
                loadedThreads.contains(where: { $0.id == currentId })
            {
                targetThreadId = currentId
            } else {
                targetThreadId = loadedThreads.first?.id
            }

            if let targetThreadId {
                self.activeThreadId = targetThreadId
                let loadedMessages = try await chatDatabase.loadMessages(threadId: targetThreadId)
                guard selectionGen == threadSelectionGeneration, activeThreadId == targetThreadId else {
                    return
                }
                self.messages = loadedMessages
            } else {
                self.activeThreadId = nil
                self.messages = []
            }

            if cachedCatalog == nil {
                cachedCatalog = try await GeminiMCPHost.loadCatalog(client: client)
            }
            self.isLoaded = true
        } catch {
            CubbyLog.gemini.error(
                "Failed loading GeminiStore: \(error.localizedDescription, privacy: .public)"
            )
            self.isLoaded = true
        }
    }

    public func refreshAPIKeyStatus() {
        let key = (try? keychain.readGeminiAPIKey())?.trimmingCharacters(in: .whitespacesAndNewlines)
        hasConfiguredAPIKey = (key?.isEmpty == false)
    }

    public func saveAPIKey(_ rawKey: String) throws {
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw KeychainError.encodingFailed
        }
        try keychain.writeGeminiAPIKey(trimmed)
        validateCatalogKey()
        hasConfiguredAPIKey = true
        if case .failed(let failure) = turnState, failure.isUnauthorized {
            offerPendingRetry()
        }
    }

    public func clearAPIKey() throws {
        try keychain.deleteGeminiAPIKey()
        validateCatalogKey()
        hasConfiguredAPIKey = false
    }

    // MARK: - Model picker

    private func validateCatalogKey() {
        let key = try? keychain.readGeminiAPIKey()
        let fingerprint = key.map { Data(SHA256.hash(data: Data($0.utf8))) }
        if preferences.keyFingerprint != fingerprint {
            refreshingModels = false
            modelKeyRevision += 1
            preferences.catalog = nil
            preferences.keyFingerprint = fingerprint
        }
    }

    private func savePreferences() async {
        do {
            try await chatDatabase.saveModelPreferences(preferences)
        } catch {
            modelNotice = "Couldn’t save Gemini settings on this device."
        }
    }

    public func refreshModels() async {
        guard !refreshingModels, let key = try? keychain.readGeminiAPIKey(), !key.isEmpty else { return }
        let revision = modelKeyRevision
        refreshingModels = true
        modelNotice = nil
        defer { if revision == modelKeyRevision { refreshingModels = false } }
        do {
            let ids = try await transport.listModels(apiKey: key)
            guard key == (try? keychain.readGeminiAPIKey()), !Task.isCancelled else { return }
            preferences.catalog = ids
            await savePreferences()
        } catch {
            if revision == modelKeyRevision && !Task.isCancelled {
                modelNotice = "Couldn’t refresh models. Check your connection and API key."
            }
        }
    }

    public func modelTitle(for id: String) -> String { preferences.title(for: id) }
    public func nickname(for id: String) -> String { preferences.nicknames[id] ?? "" }

    public func renameModel(_ id: String, nickname: String) async {
        let name = nickname.trimmingCharacters(in: .whitespacesAndNewlines)
        preferences.nicknames[id] = name.isEmpty ? nil : name
        await savePreferences()
    }

    private func offerPendingRetry() {
        if lastRetryablePrompt != nil {
            turnState = .failed(GeminiFailure(message: "Ready to retry your previous message."))
        } else {
            turnState = .idle
        }
    }

    public func selectModel(_ id: String) async {
        guard canChangeModel, availableModels.contains(id) else { return }
        if modelUnavailable, case .failed = turnState { offerPendingRetry() }
        preferences.lastSelected = id
        if let activeThreadId { preferences.byThread[activeThreadId] = id }
        await savePreferences()
    }

    // MARK: - Threads & Composer Attachments

    public func startNewThread() {
        cancelCurrentTurn()
        threadSelectionGeneration &+= 1
        activeThreadId = nil
        draftAudience = .auto
        messages = []
        turnState = .idle
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        retryableLoopContext = nil
    }

    public func selectThread(_ threadId: String) async {
        cancelCurrentTurn()
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration
        draftAudience = .auto
        activeThreadId = threadId
        turnState = .idle
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        retryableLoopContext = nil
        do {
            let loadedMessages = try await chatDatabase.loadMessages(threadId: threadId)
            guard selectionGen == threadSelectionGeneration, activeThreadId == threadId else {
                return
            }
            messages = loadedMessages
        } catch {
            CubbyLog.gemini.error(
                "Failed loading thread messages: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    public func deleteThread(_ threadId: String) async {
        if activeThreadId == threadId {
            cancelCurrentTurn()
            retryableLoopContext = nil
        }
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration
        do {
            try await chatDatabase.deleteThread(threadId: threadId)
            preferences.forgetThread(threadId)
            threads.removeAll(where: { $0.id == threadId })
            if activeThreadId == threadId {
                if let next = threads.first {
                    activeThreadId = next.id
                    let loadedMessages = try await chatDatabase.loadMessages(threadId: next.id)
                    guard selectionGen == threadSelectionGeneration, activeThreadId == next.id else {
                        return
                    }
                    messages = loadedMessages
                } else {
                    activeThreadId = nil
                    draftAudience = .auto
                    messages = []
                }
            }
            await savePreferences()
        } catch {
            CubbyLog.gemini.error(
                "Failed deleting chat thread: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    public func addAttachment(_ attachment: ComposerImageAttachment) {
        pendingAttachments.append(attachment)
    }

    public func removeAttachment(id: String) {
        pendingAttachments.removeAll(where: { $0.id == id })
    }

    public func openResultCard(_ card: GeminiResultCard) {
        CubbyLog.gemini.info(
            "Opening Gemini result card title=\(card.title, privacy: .private)"
        )
        onNavigate?(card.destination)
    }

    public func dismissFailureBanner() {
        retryableLoopContext = nil
        if case .failed = turnState {
            turnState = .idle
        }
    }

    // MARK: - Sending, Retry, Cancellation & Destructive Confirmation Gate

    public var isBusy: Bool {
        switch turnState {
        case .streaming, .executingTool:
            return true
        case .idle, .awaitingConfirmation, .failed:
            return false
        }
    }

    public func sendDraft() async {
        let prompt = draftText
        let attachments = pendingAttachments
        await submit(prompt, attachments: attachments, clearComposer: true)
    }

    public func retryLastTurn() async {
        guard !isBusy, !modelUnavailable else { return }

        // If a mid-turn round failed after initial message commit, resume that exact round cleanly.
        if let loopCtx = retryableLoopContext {
            retryableLoopContext = nil
            let generation = advanceTurnGeneration()
            let task = Task { @MainActor in
                defer {
                    if self.isCurrentTurn(generation) {
                        self.activeTask = nil
                    }
                }
                await self.runToolLoop(
                    generation: generation,
                    threadId: loopCtx.threadId,
                    userMessage: nil,
                    assistantMessageId: loopCtx.assistantMessageId,
                    createdNewThread: false,
                    userMessagePersisted: true,
                    apiKey: loopCtx.apiKey,
                    catalog: loopCtx.catalog,
                    systemInstruction: loopCtx.systemInstruction,
                    loopContents: loopCtx.loopContents,
                    startRound: loopCtx.roundIndex
                )
            }
            activeTask = task
            await task.value
            return
        }

        guard let prompt = lastRetryablePrompt else { return }
        await submit(prompt, attachments: lastRetryAttachments, clearComposer: restoredDraft)
    }

    public func sendPrompt(
        _ rawPrompt: String,
        attachments: [ComposerImageAttachment] = []
    ) async {
        await submit(rawPrompt, attachments: attachments, clearComposer: false)
    }

    private func submit(
        _ rawPrompt: String, attachments: [ComposerImageAttachment], clearComposer: Bool
    ) async {
        let trimmedPrompt = rawPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedPrompt.isEmpty || !attachments.isEmpty else {
            return
        }
        guard !isBusy, !modelUnavailable else {
            return
        }
        if case .awaitingConfirmation = turnState {
            return
        }

        refreshAPIKeyStatus()
        guard let apiKey = (try? keychain.readGeminiAPIKey())?
            .trimmingCharacters(in: .whitespacesAndNewlines),
            !apiKey.isEmpty
        else {
            hasConfiguredAPIKey = false
            retryableLoopContext = nil
            turnState = .failed(
                GeminiFailure(
                    message: "Add your Gemini API key to start planning with Cubby.",
                    isOffline: false,
                    isRetryable: false,
                    isUnauthorized: true
                )
            )
            return
        }

        // Preserve prompt/attachments in case sending fails while offline before any output arrives.
        retryableLoopContext = nil
        lastRetryablePrompt = rawPrompt
        lastRetryAttachments = attachments
        if clearComposer {
            draftText = ""
            pendingAttachments = []
        }
        turnState = .streaming

        let generation = advanceTurnGeneration()
        let task = Task { @MainActor in
            await self.runInitialTurn(
                generation: generation,
                trimmedPrompt: trimmedPrompt,
                attachments: attachments,
                apiKey: apiKey
            )
        }
        activeTask = task
        await task.value
    }

    /// Cooperatively cancels any in-flight Gemini stream or tool loop and restores idle state.
    public func cancelCurrentTurn() {
        let stoppedBeforeReply = isBusy && lastRetryablePrompt != nil
        if stoppedBeforeReply {
            restorePendingDraft()
            if let turn = provisionalTurn {
                messages.removeAll { $0.id == turn.user || $0.id == turn.assistant }
                if activeThreadId == turn.newThread { activeThreadId = nil }
                provisionalTurn = nil
            }
        }
        turnGeneration &+= 1
        activeTask?.cancel()
        activeTask = nil
        pausedContext = nil
        retryableLoopContext = nil
        if case .idle = turnState {
            return
        }
        turnState = .idle
        if stoppedBeforeReply && !restoredDraft { offerPendingRetry() }
    }

    private func restorePendingDraft() {
        guard let prompt = lastRetryablePrompt, draftText.isEmpty, pendingAttachments.isEmpty else { return }
        draftText = prompt
        pendingAttachments = lastRetryAttachments
        restoredDraft = true
    }

    /// Explicitly confirms a paused `destructiveHint == true` MCP tool call and resumes the turn.
    public func confirmPendingToolCall() async {
        guard case .awaitingConfirmation(let pending) = turnState,
            let context = pausedContext
        else {
            return
        }
        pausedContext = nil

        CubbyLog.gemini.notice(
            "User confirmed destructive MCP tool name=\(pending.toolName, privacy: .public)"
        )

        let generation = advanceTurnGeneration()
        let task = Task { @MainActor in
            await self.resumeAfterConfirmation(generation: generation, context: context)
        }
        activeTask = task
        await task.value
    }

    /// Explicitly declines a paused `destructiveHint == true` MCP tool call.
    /// Guarantees `mcpCallToolJSON` is NEVER invoked and returns cleanly to `.idle`.
    public func cancelPendingToolCall() async {
        guard case .awaitingConfirmation(let pending) = turnState,
            let context = pausedContext
        else {
            return
        }
        pausedContext = nil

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

        appendToolActivity(cancelledActivity, toMessageId: context.assistantMessageId)
        appendAssistantText(
            "Cancelled: \(pending.actionTitle) No items were removed.",
            toMessageId: context.assistantMessageId
        )
        await persistMessage(id: context.assistantMessageId)
        await refreshThreadList()
        turnState = .idle
    }

    // MARK: - Turn Generation Helpers

    private func advanceTurnGeneration() -> UInt64 {
        turnGeneration &+= 1
        return turnGeneration
    }

    private func isCurrentTurn(_ generation: UInt64) -> Bool {
        generation == turnGeneration
    }

    // MARK: - Core Turn Execution Engine

    private func runInitialTurn(
        generation: UInt64,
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

        let createdNewThread: Bool
        let threadId: String
        if let existingId = activeThreadId {
            threadId = existingId
            createdNewThread = false
        } else {
            let title = Self.deriveThreadTitle(
                from: trimmedPrompt.isEmpty
                    ? (attachments.first?.displayName ?? GeminiDefaults.defaultThreadTitle)
                    : trimmedPrompt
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

        // Snapshot prior conversation history BEFORE appending the new turn.
        var loopContents = Self.buildHistoryContents(from: messages)

        var userParts: [GeminiMessagePart] = []
        if !trimmedPrompt.isEmpty {
            userParts.append(.text(trimmedPrompt))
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
            attachments: attachments.map(\.metadata)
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

        // Keep one snapshot across tool rounds, retries and PDF generation.
        turnGuidance = preferences.instructions(for: audience)
        let systemInstruction = GeminiMCPHost.augmentedSystemInstruction(from: client) + "\n\n" + turnGuidance

        await runToolLoop(
            generation: generation,
            threadId: threadId,
            userMessage: userMessage,
            assistantMessageId: assistantMessage.id,
            createdNewThread: createdNewThread,
            userMessagePersisted: false,
            apiKey: apiKey,
            catalog: catalog,
            systemInstruction: systemInstruction,
            loopContents: loopContents,
            startRound: 0
        )
    }

    private func resumeAfterConfirmation(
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
            call: context.pendingCall,
            descriptor: context.pendingDescriptor,
            apiKey: context.apiKey,
            assistantMessageId: context.assistantMessageId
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
            remainingCalls: context.remainingCalls,
            collectedResponses: responses,
            threadId: context.threadId,
            assistantMessageId: context.assistantMessageId,
            apiKey: context.apiKey,
            catalog: context.catalog,
            systemInstruction: context.systemInstruction,
            loopContents: context.loopContents,
            roundIndex: context.roundIndex
        )
    }

    private func commitUserMessage(_ message: GeminiChatMessage, createdNewThread: Bool) async {
        provisionalTurn = nil
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        if createdNewThread { await savePreferences() }
        try? await chatDatabase.upsertMessage(message)
    }

    private func runToolLoop(
        generation: UInt64,
        threadId: String,
        userMessage: GeminiChatMessage?,
        assistantMessageId: String,
        createdNewThread: Bool,
        userMessagePersisted: Bool,
        apiKey: String,
        catalog: GeminiMCPCatalog,
        systemInstruction: String,
        loopContents: [GeminiContentTurn],
        startRound: Int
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
                model: modelName,
                systemInstruction: systemInstruction,
                contents: contents,
                tools: catalog.geminiDeclarations
            )

            var roundText = ""
            var functionCalls: [GeminiFunctionCall] = []
            var receivedAnyEvent = false

            do {
                let stream = transport.streamGenerateContent(request)
                for try await event in stream {
                    if Task.isCancelled || !isCurrentTurn(generation) {
                        throw CancellationError()
                    }
                    receivedAnyEvent = true

                    if !hasPersistedUserMessage, let userMessage {
                        hasPersistedUserMessage = true
                        await commitUserMessage(userMessage, createdNewThread: createdNewThread)
                        guard isCurrentTurn(generation) else { return }
                    }

                    switch event {
                    case .textDelta(let delta):
                        roundText += delta
                        appendAssistantText(delta, toMessageId: assistantMessageId)
                    case .functionCall(let call):
                        functionCalls.append(call)
                    case .completed:
                        break
                    }
                }
                try Task.checkCancellation()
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
                            threadId: threadId,
                            assistantMessageId: assistantMessageId,
                            apiKey: apiKey,
                            catalog: catalog,
                            systemInstruction: systemInstruction,
                            loopContents: contents,
                            roundIndex: round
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
                await commitUserMessage(userMessage, createdNewThread: createdNewThread)
                guard isCurrentTurn(generation) else { return }
            }

            // If no function calls were requested, the assistant turn is complete!
            if functionCalls.isEmpty {
                await persistMessage(id: assistantMessageId)
                await refreshThreadList()
                if isCurrentTurn(generation) {
                    turnState = .idle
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
                calls: functionCalls,
                initialResponses: [],
                threadId: threadId,
                assistantMessageId: assistantMessageId,
                apiKey: apiKey,
                catalog: catalog,
                systemInstruction: systemInstruction,
                loopContents: contents,
                roundIndex: round
            )

            guard isCurrentTurn(generation) else { return }

            switch batchOutcome {
            case .pausedForConfirmation:
                await persistMessage(id: assistantMessageId)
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
            turnState = .idle
        }
    }

    private func continueBatchAndLoop(
        generation: UInt64,
        remainingCalls: [GeminiFunctionCall],
        collectedResponses: [GeminiMessagePart],
        threadId: String,
        assistantMessageId: String,
        apiKey: String,
        catalog: GeminiMCPCatalog,
        systemInstruction: String,
        loopContents: [GeminiContentTurn],
        roundIndex: Int
    ) async {
        let batchOutcome = await processToolCallBatch(
            generation: generation,
            calls: remainingCalls,
            initialResponses: collectedResponses,
            threadId: threadId,
            assistantMessageId: assistantMessageId,
            apiKey: apiKey,
            catalog: catalog,
            systemInstruction: systemInstruction,
            loopContents: loopContents,
            roundIndex: roundIndex
        )

        guard isCurrentTurn(generation) else { return }

        switch batchOutcome {
        case .pausedForConfirmation:
            await persistMessage(id: assistantMessageId)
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
            var nextContents = loopContents
            nextContents.append(GeminiContentTurn(role: .tool, parts: responseParts))
            await runToolLoop(
                generation: generation,
                threadId: threadId,
                userMessage: nil,
                assistantMessageId: assistantMessageId,
                createdNewThread: false,
                userMessagePersisted: true,
                apiKey: apiKey,
                catalog: catalog,
                systemInstruction: systemInstruction,
                loopContents: nextContents,
                startRound: roundIndex + 1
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
        calls: [GeminiFunctionCall],
        initialResponses: [GeminiMessagePart],
        threadId: String,
        assistantMessageId: String,
        apiKey: String,
        catalog: GeminiMCPCatalog,
        systemInstruction: String,
        loopContents: [GeminiContentTurn],
        roundIndex: Int
    ) async -> ToolBatchOutcome {
        var responses = initialResponses

        for index in calls.indices {
            if Task.isCancelled || !isCurrentTurn(generation) {
                return .cancelled
            }

            let call = calls[index]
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
                    completedResponses: responses
                )
                turnState = .awaitingConfirmation(pending)
                CubbyLog.gemini.notice(
                    "Paused for user confirmation tool=\(descriptor.name, privacy: .public) items=\(pending.affectedItems.count, privacy: .public)"
                )
                return .pausedForConfirmation

            case .autoExecute(let descriptor):
                let result = await executeSingleToolCall(
                    generation: generation,
                    call: call,
                    descriptor: descriptor,
                    apiKey: apiKey,
                    assistantMessageId: assistantMessageId
                )
                switch result {
                case .cancelled:
                    return .cancelled
                case .completed(let part):
                    responses.append(part)
                }
            }
        }

        return .completed(responses)
    }

    private func executeSingleToolCall(
        generation: UInt64,
        call: GeminiFunctionCall,
        descriptor: GeminiMCPToolDescriptor,
        apiKey: String,
        assistantMessageId: String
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

        let clock = ContinuousClock()
        let start = clock.now

        do {
            try Task.checkCancellation()
            let outcome = try await GeminiMCPHost.executeTool(
                call: call,
                descriptor: descriptor,
                client: client,
                pdfRenderer: pdfRenderer,
                generatePDF: { [transport, modelName, turnGuidance] brief in
                    try await transport.generatePDF(apiKey: apiKey, model: modelName, brief: brief + "\n\n" + turnGuidance)
                }
            )
            guard isCurrentTurn(generation) else { return .cancelled }

            let elapsed = clock.now - start
            let ms = Int(
                (elapsed.components.seconds * 1000)
                    + (elapsed.components.attoseconds / 1_000_000_000_000_000)
            )

            let completedPill = ToolActivitySummary(
                toolName: descriptor.name,
                displayLabel: label,
                durationMilliseconds: ms,
                succeeded: outcome.succeeded,
                errorSummary: outcome.errorSummary
            )
            appendToolActivity(completedPill, toMessageId: assistantMessageId)
            if !outcome.resultCards.isEmpty {
                appendResultCards(outcome.resultCards, toMessageId: assistantMessageId)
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
                        responseJSON: outcome.responseJSON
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

    // MARK: - Message Mutation & Persistence Helpers

    private func appendAssistantText(_ delta: String, toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        if !messages[index].text.isEmpty && !delta.hasPrefix("\n") && delta.hasPrefix("Cancelled:") {
            messages[index].text += "\n\n" + delta
        } else {
            messages[index].text += delta
        }
    }

    private func appendToolActivity(_ summary: ToolActivitySummary, toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        messages[index].toolActivities.append(summary)
    }

    private func appendResultCards(_ cards: [GeminiResultCard], toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        for card in cards {
            if !messages[index].resultCards.contains(where: { $0.destination == card.destination }) {
                messages[index].resultCards.append(card)
            }
        }
    }

    private func persistMessage(id: String) async {
        guard let message = messages.first(where: { $0.id == id }) else { return }
        if message.role == .model
            && message.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && message.toolActivities.isEmpty
            && message.resultCards.isEmpty
        {
            messages.removeAll(where: { $0.id == id })
            return
        }
        try? await chatDatabase.upsertMessage(message)
    }

    private func refreshThreadList() async {
        if let updated = try? await chatDatabase.listThreads() {
            threads = updated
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
            if userMessage != nil && createdNewThread {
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

    /// Converts persisted messages into valid Gemini conversation turns:
    /// - Preserves photo-only user turns via a concise attachment placeholder so roles never drift
    /// - Drops any leading `model` turns
    /// - Coalesces consecutive turns sharing the same role into a single turn
    public nonisolated static func buildHistoryContents(
        from messages: [GeminiChatMessage]
    ) -> [GeminiContentTurn] {
        var turns: [GeminiContentTurn] = []

        for message in messages {
            let trimmed = message.text.trimmingCharacters(in: .whitespacesAndNewlines)
            var parts: [GeminiMessagePart] = []

            if !trimmed.isEmpty {
                parts.append(.text(trimmed))
            } else if message.role == .user && !message.attachments.isEmpty {
                let names = message.attachments.map(\.displayName).joined(separator: ", ")
                parts.append(.text("[Attached photo: \(names)]"))
            } else if message.role == .model && !message.toolActivities.isEmpty {
                parts.append(.text("[Completed \(message.toolActivities.count) Vault action(s)]"))
            }

            guard !parts.isEmpty else { continue }
            appendTurnCoalescing(GeminiContentTurn(role: message.role, parts: parts), into: &turns)
        }

        // Gemini REST API requires conversation history to start with a `user` turn.
        while turns.first?.role == .model {
            turns.removeFirst()
        }

        return turns
    }

    private nonisolated static func appendTurnCoalescing(
        _ turn: GeminiContentTurn,
        into turns: inout [GeminiContentTurn]
    ) {
        if let last = turns.last, last.role == turn.role {
            turns[turns.count - 1] = GeminiContentTurn(
                role: last.role,
                parts: last.parts + turn.parts
            )
        } else {
            turns.append(turn)
        }
    }

    private nonisolated static func encodeErrorJSON(_ message: String) -> String {
        let payload: [String: String] = ["error": message]
        if let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]) {
            return String(decoding: data, as: UTF8.self)
        }
        return #"{"error":"Tool execution failed."}"#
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

    private static func deriveThreadTitle(from prompt: String) -> String {
        let singleLine = prompt
            .replacingOccurrences(of: "\n", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !singleLine.isEmpty else {
            return GeminiDefaults.defaultThreadTitle
        }
        if singleLine.count <= 48 {
            return singleLine
        }
        return String(singleLine.prefix(47)) + "…"
    }
}
