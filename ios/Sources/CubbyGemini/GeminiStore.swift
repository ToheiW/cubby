import CryptoKit
import CubbyClient
import Foundation
import Observation
import os

/// Internal state preserved while the turn state machine is paused at `.awaitingConfirmation`.
struct PausedToolBatchContext {
    let requestId: String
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
    let toolPolicy: GeminiToolExecutionPolicy
}

/// Internal state preserved when a mid-turn round fails with a retryable error after prior rounds
/// or partial output have already committed, so tapping Retry resumes cleanly without duplicating
/// messages or re-running earlier tool calls.
struct RetryableLoopContext {
    let requestId: String
    let threadId: String
    let assistantMessageId: String
    let apiKey: String
    let catalog: GeminiMCPCatalog
    let systemInstruction: String
    let loopContents: [GeminiContentTurn]
    let roundIndex: Int
    let toolPolicy: GeminiToolExecutionPolicy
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
    public internal(set) var turnState: GeminiTurnState = .idle
    public internal(set) var threads: [GeminiChatThread] = []
    public internal(set) var activeThreadId: String?
    public internal(set) var messages: [GeminiChatMessage] = []
    public internal(set) var hasConfiguredAPIKey: Bool = false
    public internal(set) var isLoaded: Bool = false
    public internal(set) var lastRetryablePrompt: String?

    var provisionalTurn: (user: String, assistant: String, newThread: String?)?
    private var restoredDraft = false
    var isRestoringScopedDraft = false
    public var draftText: String = "" {
        didSet {
            restoredDraft = false
            if !isRestoringScopedDraft {
                if draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    activeShortcut = nil
                }
                scheduleScopedDraftSave()
            }
        }
    }
    public var pendingAttachments: [ComposerImageAttachment] = [] {
        didSet { restoredDraft = false }
    }
    private let initialModel: String
    var preferences = GeminiModelPreferences()
    var draftAudience = GeminiAudience.auto
    var turnGuidance = ""

    // MARK: - Context-Aware Planning, Scoped Drafts, Banners & Temporary Previews

    public private(set) var presentationMode: GeminiPresentationMode = .hidden
    public internal(set) var currentScope: PlanningDraftScope = .general
    public internal(set) var planningContext: PlanningContextSnapshot?
    public internal(set) var availableClassPulse: PlanningClassPulseSnapshot?
    public var includeClassPulse: Bool = true
    public internal(set) var isContextRemoved: Bool = false
    public internal(set) var selectedContextAssetIds: Set<String> = []
    public internal(set) var contextUpdateNotice: String?
    public internal(set) var unavailableSourceNotice: String?
    public internal(set) var activeShortcut: PlanningShortcut?
    public var isOffline: Bool = false
    public internal(set) var activeRequestConflict: ActiveRequestConflict?
    public internal(set) var activeBanner: GeminiGlobalBanner?
    public internal(set) var previewsByMaterialId: [String: TemporaryPreviewMaterial] = [:]

    var resolvedVaultId: String = ""
    var lastDraftFingerprint: String?
    var draftSaveTask: Task<Void, Never>?
    var activeRequestId: String?
    var currentJob: GeminiJob?
    var resumePending = false
    var progressText: String?
    var background = GeminiBackground()
    var cancelledRequestIds: Set<String> = []
    var activeTurnCreatedPreviewTitle: String?
    var activeTurnCreatedPreviewMaterialId: String?

    public var isAwaitingConfirmation: Bool {
        if case .awaitingConfirmation = turnState { return true }
        return false
    }

    public var hasActiveRequest: Bool {
        isBusy || isAwaitingConfirmation || resumePending
    }

    public var canSendDraft: Bool {
        guard !resumePending, !isOffline, hasConfiguredAPIKey, !isBusy, !modelUnavailable, !isAwaitingConfirmation else {
            return false
        }
        return !draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !pendingAttachments.isEmpty
    }

    public func setPresentationMode(_ mode: GeminiPresentationMode) {
        presentationMode = mode
        if mode != .hidden,
            let banner = activeBanner,
            case .resultReady = banner.kind,
            banner.identity.threadId == activeThreadId
        {
            activeBanner = nil
        }
    }

    public var thinkingLevel: GeminiThinkingLevel {
        preferences.thinkingLevel.flatMap(GeminiThinkingLevel.init) ?? GeminiDefaults.defaultThinkingLevel
    }

    public func selectThinkingLevel(_ level: GeminiThinkingLevel) async {
        guard canChangeModel else { return }
        preferences.thinkingLevel = level.rawValue
        await savePreferences()
    }

    public var preferLocalHTMLPDF: Bool {
        preferences.preferLocalHTMLPDF ?? false
    }

    public func setPreferLocalHTMLPDF(_ enabled: Bool) async {
        guard canChangeModel else { return }
        preferences.preferLocalHTMLPDF = enabled
        await savePreferences()
    }

    var enabledToolGroups: Set<GeminiToolGroup> = []

    var audience: GeminiAudience {
        guard let activeThreadId else { return draftAudience }
        return preferences.audienceByThread?[activeThreadId].flatMap(GeminiAudience.init) ?? .auto
    }

    func selectAudience(_ selection: GeminiAudience) async {
        guard canChangeModel else { return }
        guard let activeThreadId else {
            draftAudience = selection
            scheduleScopedDraftSave()
            return
        }
        setAudience(selection, for: activeThreadId)
        await savePreferences()
    }

    func setAudience(_ selection: GeminiAudience, for id: String) {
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
    public internal(set) var refreshingModels = false
    public internal(set) var modelNotice: String?
    public var modelName: String {
        if let activeThreadId { return preferences.byThread[activeThreadId] ?? initialModel }
        return preferences.lastSelected ?? initialModel
    }
    public internal(set) var modelKeyRevision = 0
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
    public var onEditClassPulse: (@MainActor () -> Void)?

    let client: CubbyClient
    let transport: any GeminiTransport
    let keychain: any KeychainStore
    let pdfRenderer: any PdfRendererPort
    let chatDatabase: GeminiChatDatabase
    let previewStorage: TemporaryPreviewStorage
    let maxToolRounds: Int

    var cachedCatalog: GeminiMCPCatalog?
    /// Models whose `v1beta/interactions` code execution did not emit native `application/pdf`
    /// file parts in this session, so subsequent PDF calls include the compressed stdout fallback
    /// on the first try instead of paying for a retry.
    var pdfStdoutFallbackModels: Set<String> = []
    var activeTask: Task<Void, Never>? {
        didSet {
            if activeTask == nil { background.end(success: false) }
        }
    }
    var pausedContext: PausedToolBatchContext?
    var retryableLoopContext: RetryableLoopContext?
    var lastRetryAttachments: [ComposerImageAttachment] = []

    /// Monotonic generation counters guarding async turn teardown and thread loads against
    /// out-of-order completion or cancelled-task clobbering.
    var turnGeneration: UInt64 = 0
    var threadSelectionGeneration: UInt64 = 0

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
        self.previewStorage = TemporaryPreviewStorage(chatDatabaseURL: chatDatabase.databaseURL)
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

    // MARK: - Threads & Composer Attachments

    public func startNewThread() {
        cancelCurrentTurn()
        threadSelectionGeneration &+= 1
        activeThreadId = nil
        currentScope = .general
        planningContext = nil
        includeClassPulse = true
        isContextRemoved = false
        selectedContextAssetIds = []
        contextUpdateNotice = nil
        unavailableSourceNotice = nil
        activeShortcut = nil
        lastDraftFingerprint = nil
        draftAudience = .auto
        enabledToolGroups = []
        messages = []
        previewsByMaterialId = [:]
        turnState = .idle
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        retryableLoopContext = nil
        Task { @MainActor [weak self] in
            await self?.refreshAvailableClassPulse()
        }
    }

    public func selectThread(_ threadId: String) async {
        cancelCurrentTurn()
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration
        draftAudience = .auto
        enabledToolGroups = []
        activeThreadId = threadId
        planningContext = nil
        isContextRemoved = false
        selectedContextAssetIds = []
        contextUpdateNotice = nil
        unavailableSourceNotice = nil
        activeShortcut = nil
        turnState = .idle
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        retryableLoopContext = nil
        do {
            let loadedMessages = try await chatDatabase.loadMessages(threadId: threadId)
            let loadedPreviews = try await chatDatabase.loadPreviewMaterials(threadId: threadId)
            guard selectionGen == threadSelectionGeneration, activeThreadId == threadId else {
                return
            }
            messages = loadedMessages
            installLoadedPreviews(loadedPreviews)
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
        if activeBanner?.identity.threadId == threadId {
            activeBanner = nil
        }
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration
        do {
            try await chatDatabase.deleteThread(threadId: threadId)
            await previewStorage.deletePreviews(forThreadId: threadId)
            preferences.forgetThread(threadId)
            threads.removeAll(where: { $0.id == threadId })
            for (materialId, material) in previewsByMaterialId where material.threadId == threadId {
                previewsByMaterialId.removeValue(forKey: materialId)
            }
            if activeThreadId == threadId {
                if let next = threads.first {
                    activeThreadId = next.id
                    let loadedMessages = try await chatDatabase.loadMessages(threadId: next.id)
                    let loadedPreviews = try await chatDatabase.loadPreviewMaterials(threadId: next.id)
                    guard selectionGen == threadSelectionGeneration, activeThreadId == next.id else {
                        return
                    }
                    messages = loadedMessages
                    installLoadedPreviews(loadedPreviews)
                } else {
                    activeThreadId = nil
                    draftAudience = .auto
                    messages = []
                    previewsByMaterialId = [:]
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
        if resumePending { cancelCurrentTurn() }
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
        guard !isOffline else { return }
        let prompt = draftText
        let attachments = pendingAttachments
        await submit(prompt, attachments: attachments, clearComposer: true)
    }

    public func retryLastTurn() async {
        guard !isOffline, !isBusy, !modelUnavailable else { return }

        if resumePending { await resumeSavedWork(); return }

        // If a mid-turn round failed after initial message commit, resume that exact round cleanly.
        if let loopCtx = retryableLoopContext {
            retryableLoopContext = nil
            let generation = advanceTurnGeneration()
            activeRequestId = loopCtx.requestId
            let task = Task { @MainActor in
                defer {
                    if self.isCurrentTurn(generation) {
                        self.activeTask = nil
                    }
                }
                await self.runToolLoop(
                    generation: generation,
                    requestId: loopCtx.requestId,
                    threadId: loopCtx.threadId,
                    userMessage: nil,
                    assistantMessageId: loopCtx.assistantMessageId,
                    createdNewThread: false,
                    userMessagePersisted: true,
                    apiKey: loopCtx.apiKey,
                    catalog: loopCtx.catalog,
                    systemInstruction: loopCtx.systemInstruction,
                    loopContents: loopCtx.loopContents,
                    startRound: loopCtx.roundIndex,
                    toolPolicy: loopCtx.toolPolicy,
                    sentScopeKey: nil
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
        guard !isOffline, !resumePending else { return }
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

        discardJob()
        // Preserve prompt/attachments in case sending fails while offline before any output arrives.
        retryableLoopContext = nil
        lastRetryablePrompt = rawPrompt
        lastRetryAttachments = attachments
        if clearComposer {
            isRestoringScopedDraft = true
            draftText = ""
            pendingAttachments = []
            isRestoringScopedDraft = false
        }
        turnState = .streaming

        let requestId = UUID().uuidString
        activeRequestId = requestId
        activeTurnCreatedPreviewTitle = nil
        activeTurnCreatedPreviewMaterialId = nil
        let generation = advanceTurnGeneration()
        let task = Task { @MainActor in
            await self.runInitialTurn(
                generation: generation,
                requestId: requestId,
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
        if let id = currentJob?.interaction, let live = transport as? URLSessionGeminiTransport,
           let key = try? keychain.readGeminiAPIKey() {
            Task { await live.cancelPDF(apiKey: key, id: id) }
        }
        background.end(success: true)
        discardJob()
        let stoppedBeforeReply = isBusy && lastRetryablePrompt != nil
        if let activeRequestId {
            cancelledRequestIds.insert(activeRequestId)
            if activeBanner?.identity.requestId == activeRequestId {
                activeBanner = nil
            }
        }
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
        activeRequestId = nil
        pausedContext = nil
        retryableLoopContext = nil
        if case .idle = turnState {
            return
        }
        turnState = .idle
        if stoppedBeforeReply && !restoredDraft { offerPendingRetry() }
    }

    func restorePendingDraft() {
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
        if activeBanner?.identity.requestId == context.requestId {
            activeBanner = nil
        }

        CubbyLog.gemini.notice(
            "User confirmed destructive MCP tool name=\(pending.toolName, privacy: .public)"
        )

        let generation = advanceTurnGeneration()
        activeRequestId = context.requestId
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
        discardJob()
        pausedContext = nil
        cancelledRequestIds.insert(context.requestId)
        if activeBanner?.identity.requestId == context.requestId {
            activeBanner = nil
        }
        activeRequestId = nil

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
        let cancellationSuffix: String
        switch pending.toolName {
        case "save_monthly_report_draft":
            cancellationSuffix = "Your manually edited draft was kept unchanged."
        case "update_class_teaching_pulse":
            cancellationSuffix = "Your manually edited Class Pulse was kept unchanged."
        default:
            cancellationSuffix = "No items were removed."
        }
        appendAssistantText(
            "Cancelled: \(pending.actionTitle) \(cancellationSuffix)",
            toMessageId: context.assistantMessageId
        )
        await persistMessage(id: context.assistantMessageId)
        await refreshThreadList()
        turnState = .idle
    }

    // MARK: - Message Mutation & Persistence Helpers

    func appendAssistantText(_ delta: String, toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        if !messages[index].text.isEmpty && !delta.hasPrefix("\n") && delta.hasPrefix("Cancelled:") {
            messages[index].text += "\n\n" + delta
        } else {
            messages[index].text += delta
        }
    }

    func appendToolActivity(_ summary: ToolActivitySummary, toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        messages[index].toolActivities.append(summary)
    }

    func appendResultCards(_ cards: [GeminiResultCard], toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        for card in cards {
            if !messages[index].resultCards.contains(where: { $0.destination == card.destination }) {
                messages[index].resultCards.append(card)
            }
        }
    }

    func appendPreviewMaterialId(_ materialId: String, toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        if !messages[index].previewMaterialIds.contains(materialId) {
            messages[index].previewMaterialIds.append(materialId)
        }
    }

    func persistMessage(id: String, removeIfEmpty: Bool = true) async {
        guard let message = messages.first(where: { $0.id == id }) else { return }
        if message.role == .model
            && message.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && message.toolActivities.isEmpty
            && message.resultCards.isEmpty
            && message.previewMaterialIds.isEmpty
        {
            if removeIfEmpty {
                messages.removeAll(where: { $0.id == id })
            }
            return
        }
        try? await chatDatabase.upsertMessage(message)
    }

    func refreshThreadList() async {
        if let updated = try? await chatDatabase.listThreads() {
            threads = updated
        }
    }

    /// Converts persisted messages into valid Gemini conversation turns:
    /// - Preserves photo-only user turns via a concise attachment placeholder so roles never drift
    /// Builds Gemini REST `contents` history from persisted chat messages:
    /// - Caps history to the most recent `maxHistoryMessages` messages (default 8 = 4 exchanges)
    /// - Trims verbose earlier assistant replies before the most recent exchange
    /// - Deduplicates identical `PlanningContextSnapshot` blocks (keeping only the latest copy,
    ///   and omitting any copy matching `activeContextText`)
    /// - Drops any leading `model` turns
    /// - Coalesces consecutive turns sharing the same role into a single turn
    public nonisolated static func buildHistoryContents(
        from messages: [GeminiChatMessage],
        activeContextText: String? = nil,
        activeClassPulseText: String? = nil,
        maxHistoryMessages: Int = 8,
        maxHistoricalAssistantChars: Int = 600
    ) -> [GeminiContentTurn] {
        let windowed = messages.count > maxHistoryMessages
            ? Array(messages.suffix(maxHistoryMessages))
            : messages

        // Find the latest index of each identical formatted context block so repeated Lesson/Slot
        // headers are not re-billed on every turn of a multi-message thread.
        var lastIndexByContext: [String: Int] = [:]
        var formattedContexts: [Int: String] = [:]
        var lastIndexByPulse: [String: Int] = [:]
        var formattedPulses: [Int: String] = [:]
        for (index, message) in windowed.enumerated() where message.role == .user {
            if let sentContext = message.sentContext {
                let formatted = sentContext.formattedPromptContext()
                formattedContexts[index] = formatted
                lastIndexByContext[formatted] = index
            }
            if let sentPulse = message.sentClassPulse {
                let formatted = sentPulse.formattedPromptContext()
                formattedPulses[index] = formatted
                lastIndexByPulse[formatted] = index
            }
        }

        let recentBoundary = max(0, windowed.count - 2)
        var turns: [GeminiContentTurn] = []

        for (index, message) in windowed.enumerated() {
            let trimmed = message.text.trimmingCharacters(in: .whitespacesAndNewlines)
            var parts: [GeminiMessagePart] = []

            if let formatted = formattedContexts[index],
                formatted != activeContextText,
                lastIndexByContext[formatted] == index
            {
                parts.append(.text(formatted))
            }

            if let formattedPulse = formattedPulses[index],
                formattedPulse != activeClassPulseText,
                lastIndexByPulse[formattedPulse] == index
            {
                parts.append(.text(formattedPulse))
            }

            if !trimmed.isEmpty {
                if message.role == .model,
                    index < recentBoundary,
                    trimmed.count > maxHistoricalAssistantChars
                {
                    let cutoff = trimmed.index(trimmed.startIndex, offsetBy: maxHistoricalAssistantChars)
                    parts.append(.text(String(trimmed[..<cutoff]) + "… [earlier reply trimmed]"))
                } else {
                    parts.append(.text(trimmed))
                }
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

    /// Compacts oversized MCP JSON tool outputs before appending them to the active tool loop so
    /// large search/overview payloads do not bloat every subsequent round's input tokens.
    nonisolated static func compactToolResponseJSON(_ raw: String, maxChars: Int = 8_000) -> String {
        guard raw.count > maxChars else { return raw }
        let prefix = String(raw.prefix(maxChars))
        let payload: [String: Any] = [
            "truncated": true,
            "original_chars": raw.count,
            "partial_json": prefix,
            "note": "Output trimmed to save tokens; narrow your query or inspect a specific item ID if needed.",
        ]
        if let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]) {
            return String(decoding: data, as: UTF8.self)
        }
        return prefix
    }

    /// Replaces inline binary attachments (photos / Vault PDFs) with lightweight text placeholders
    /// after Round 0 so multi-round tool loops do not re-bill multimodal payloads on every round.
    nonisolated static func strippingInlineData(
        from turns: [GeminiContentTurn]
    ) -> [GeminiContentTurn] {
        turns.map { turn in
            let parts = turn.parts.map { part -> GeminiMessagePart in
                if case .inlineData(let attachment) = part {
                    return .text("[Attached \(attachment.mimeType) already provided in this turn]")
                }
                return part
            }
            return GeminiContentTurn(role: turn.role, parts: parts)
        }
    }

    /// Returns a concise local confirmation when a standalone PDF tool call succeeded
    /// without needing a follow-up question, allowing the tool loop to skip an extra full-context
    /// Gemini summary round.
    nonisolated static func standalonePDFCompletionText(
        for calls: [GeminiFunctionCall],
        responses: [GeminiMessagePart],
        allowHTMLShortcut: Bool = false
    ) -> String? {
        guard calls.count == 1, responses.count == 1 else { return nil }
        let toolName = calls[0].name
        let isEligibleTool = toolName == GeminiMCPHost.generatePDFToolName
            || (allowHTMLShortcut && toolName == GeminiMCPHost.renderHTMLToPDFAssetToolName)
        guard isEligibleTool,
            case .functionResponse(let response) = responses[0],
            response.name == toolName,
            let data = response.responseJSON.data(using: .utf8),
            let payload = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            payload["error"] == nil,
            (payload["needs_lesson_destination"] as? Bool) != true
        else {
            return nil
        }
        if (payload["saved_to_vault"] as? Bool) == true {
            return "Saved your PDF to the Vault."
        }
        if (payload["status"] as? String) == "preview_ready" {
            return "Your PDF preview is ready below."
        }
        return nil
    }

    nonisolated static func appendTurnCoalescing(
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

    nonisolated static func encodeErrorJSON(_ message: String) -> String {
        let payload: [String: String] = ["error": message]
        if let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]) {
            return String(decoding: data, as: UTF8.self)
        }
        return #"{"error":"Tool execution failed."}"#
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
