import CryptoKit
import CubbyClient
import Foundation
import Observation
import os

/// `@MainActor` `@Observable` store projecting Planning Chat UI state (`ADR-0016`, `ADR-0018`, `ADR-0021`).
///
/// Owns thread/draft/context selection, Keychain & model preferences, and Temporary Preview
/// projection while delegating turn execution, checkpointing, destructive-tool confirmation, and
/// ADR-0021 resumable PDF orchestration to `PlanningChatTurnEngine`.
@MainActor
@Observable
public final class GeminiStore {
    public internal(set) var threads: [GeminiChatThread] = []
    public internal(set) var activeThreadId: String?
    public internal(set) var messages: [GeminiChatMessage] = []
    public internal(set) var hasConfiguredAPIKey: Bool = false
    public internal(set) var isLoaded: Bool = false
    public internal(set) var lastRetryablePrompt: String?

    var restoredDraft = false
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
    public internal(set) var recentMaterials: [RecentGeneratedMaterial] = []

    var resolvedVaultId: String = ""
    var lastDraftFingerprint: String?
    var draftSaveTask: Task<Void, Never>?

    // MARK: - Turn Engine Projection

    let turnEngine: PlanningChatTurnEngine

    public var turnState: GeminiTurnState { turnEngine.turnState }
    public var isBusy: Bool { turnEngine.isBusy }
    public var isAwaitingConfirmation: Bool { turnEngine.isAwaitingConfirmation }
    public var hasActiveRequest: Bool { turnEngine.hasActiveRequest }

    var progressText: String? { turnEngine.progressText }
    var resumePending: Bool { turnEngine.isResumePending }
    var jobScope: String { turnEngine.jobScope }
    var classroomThread: Bool { turnEngine.isClassroomThread }

    var background: GeminiBackground {
        get { turnEngine.background }
        set { turnEngine.background = newValue }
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
    public var onAssetFileReplaced: (@MainActor (_ previousRelativePath: String?, _ newLocalFilePath: String?) -> Void)?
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
    var lastRetryAttachments: [ComposerImageAttachment] = []

    /// Monotonic generation counter guarding async thread loads against out-of-order completion.
    var threadSelectionGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        transport: any GeminiTransport,
        keychain: any KeychainStore,
        pdfRenderer: any PdfRendererPort,
        chatDatabase: GeminiChatDatabase,
        modelName: String = GeminiDefaults.defaultModel,
        maxToolRounds: Int = GeminiDefaults.maxToolRounds,
        retryPolicy: GeminiRetryPolicy = .live,
        onVaultDidMutate: (@MainActor () -> Void)? = nil,
        onNavigate: (@MainActor (GeminiResultDestination) -> Void)? = nil
    ) {
        let previewStorage = TemporaryPreviewStorage(chatDatabaseURL: chatDatabase.databaseURL)
        self.client = client
        self.transport = transport
        self.keychain = keychain
        self.pdfRenderer = pdfRenderer
        self.chatDatabase = chatDatabase
        self.previewStorage = previewStorage
        self.initialModel = modelName
        self.maxToolRounds = max(1, maxToolRounds)
        self.onVaultDidMutate = onVaultDidMutate
        self.onNavigate = onNavigate
        self.turnEngine = PlanningChatTurnEngine(
            client: client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: chatDatabase,
            previewStorage: previewStorage,
            maxToolRounds: maxToolRounds,
            retryPolicy: retryPolicy
        )
        self.turnEngine.host = self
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
        retryPolicy: GeminiRetryPolicy = .live,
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
            retryPolicy: retryPolicy,
            onVaultDidMutate: onVaultDidMutate,
            onNavigate: onNavigate
        )
    }

    // MARK: - Threads & Composer Attachments

    public func startNewThread() {
        turnEngine.resetForNavigation()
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
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        Task { @MainActor [weak self] in
            await self?.refreshAvailableClassPulse()
        }
    }

    public func selectThread(_ threadId: String) async {
        turnEngine.resetForNavigation()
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
        lastRetryablePrompt = nil
        lastRetryAttachments = []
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
            turnEngine.resetForNavigation()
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
            recentMaterials.removeAll(where: { $0.threadId == threadId })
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
        turnEngine.dismissFailure()
    }

    // MARK: - Turn Intents (Delegated to PlanningChatTurnEngine)

    public func sendDraft() async {
        guard !isOffline else { return }
        let prompt = draftText
        let attachments = pendingAttachments
        await submit(prompt, attachments: attachments, clearComposer: true)
    }

    public func retryLastTurn() async {
        guard !isOffline, !isBusy, !modelUnavailable else { return }
        if resumePending {
            await resumeSavedWork()
            return
        }
        if await turnEngine.retryMidTurnLoopIfAvailable() {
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

    public func resumeSavedWork() async {
        guard resumePending, !isOffline, !isBusy, !isAwaitingConfirmation else { return }
        await load()
    }

    /// Cooperatively cancels any in-flight Gemini stream, tool loop, or background PDF job.
    public func cancelCurrentTurn() {
        turnEngine.cancelCurrentTurn(offerRetryOnEarlyStop: true)
    }

    /// Explicitly confirms a paused `destructiveHint == true` MCP tool call and resumes the turn.
    public func confirmPendingToolCall() async {
        await turnEngine.confirmPendingToolCall()
    }

    /// Explicitly declines a paused `destructiveHint == true` MCP tool call.
    /// Guarantees `mcpCallToolJSON` is NEVER invoked and returns cleanly to `.idle`.
    public func cancelPendingToolCall() async {
        await turnEngine.cancelPendingToolCall()
    }

    func preferredPDFModel(fallback: String) -> String {
        turnEngine.preferredPDFModel(fallback: fallback)
    }

    func waitForActiveTurn() async {
        await turnEngine.waitForActiveTurn()
    }

    private func submit(
        _ rawPrompt: String,
        attachments: [ComposerImageAttachment],
        clearComposer: Bool
    ) async {
        guard !isOffline, !resumePending else { return }
        let trimmedPrompt = rawPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedPrompt.isEmpty || !attachments.isEmpty else {
            return
        }
        guard !isBusy, !modelUnavailable, !isAwaitingConfirmation else {
            return
        }

        refreshAPIKeyStatus()
        guard let apiKey = (try? keychain.readGeminiAPIKey())?
            .trimmingCharacters(in: .whitespacesAndNewlines),
            !apiKey.isEmpty
        else {
            hasConfiguredAPIKey = false
            turnEngine.failWithoutActiveTurn(
                GeminiFailure(
                    message: "Add your Gemini API key to start planning with Cubby.",
                    isOffline: false,
                    isRetryable: false,
                    isUnauthorized: true
                )
            )
            return
        }

        lastRetryablePrompt = rawPrompt
        lastRetryAttachments = attachments
        if clearComposer {
            isRestoringScopedDraft = true
            draftText = ""
            pendingAttachments = []
            isRestoringScopedDraft = false
        }

        await turnEngine.startInitialTurn(
            trimmedPrompt: trimmedPrompt,
            attachments: attachments,
            apiKey: apiKey
        )
    }

    func restorePendingDraft() {
        guard let prompt = lastRetryablePrompt, draftText.isEmpty, pendingAttachments.isEmpty else { return }
        draftText = prompt
        pendingAttachments = lastRetryAttachments
        restoredDraft = true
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

    // MARK: - Pure History & Payload Formatting Helpers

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

        while turns.first?.role == .model {
            turns.removeFirst()
        }

        return turns
    }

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
}
