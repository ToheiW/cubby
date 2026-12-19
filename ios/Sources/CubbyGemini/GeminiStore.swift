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
    public private(set) var isLoaded: Bool = false
    public internal(set) var lastRetryablePrompt: String?

    private var provisionalTurn: (user: String, assistant: String, newThread: String?)?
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
    public var onEditClassPulse: (@MainActor () -> Void)?

    let client: CubbyClient
    let transport: any GeminiTransport
    let keychain: any KeychainStore
    let pdfRenderer: any PdfRendererPort
    let chatDatabase: GeminiChatDatabase
    let previewStorage: TemporaryPreviewStorage
    private let maxToolRounds: Int

    private var cachedCatalog: GeminiMCPCatalog?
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
    private var lastRetryAttachments: [ComposerImageAttachment] = []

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

    // MARK: - Lifecycle & API Key Management

    public func load() async {
        guard !isBusy, !isAwaitingConfirmation else { return }
        refreshAPIKeyStatus()
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration

        do {
            try await chatDatabase.initialize()
            await ensureVaultIdLoaded()
            if !isLoaded {
                preferences = (try? await chatDatabase.loadModelPreferences()) ?? GeminiModelPreferences()
                validateCatalogKey()
            }
            let loadedThreads = try await chatDatabase.listThreads()
            guard selectionGen == threadSelectionGeneration else { return }
            self.threads = loadedThreads

            let saved = try await chatDatabase.loadJob(scope: jobScope)
            guard selectionGen == threadSelectionGeneration, !isBusy, !isAwaitingConfirmation else { return }
            let targetThreadId: String?
            if let saved, loadedThreads.contains(where: { $0.id == saved.thread }) {
                targetThreadId = saved.thread
            } else if let currentId = activeThreadId,
                loadedThreads.contains(where: { $0.id == currentId })
            {
                targetThreadId = currentId
            } else {
                targetThreadId = loadedThreads.first?.id
            }

            if let targetThreadId {
                self.activeThreadId = targetThreadId
                let loadedMessages = try await chatDatabase.loadMessages(threadId: targetThreadId)
                let loadedPreviews = try await chatDatabase.loadPreviewMaterials(threadId: targetThreadId)
                guard selectionGen == threadSelectionGeneration, activeThreadId == targetThreadId else {
                    return
                }
                self.messages = loadedMessages
                self.installLoadedPreviews(loadedPreviews)
            } else {
                self.activeThreadId = nil
                self.messages = []
                self.previewsByMaterialId = [:]
            }

            if cachedCatalog == nil {
                cachedCatalog = try await GeminiMCPHost.loadCatalog(client: client)
            }
            await refreshAvailableClassPulse()
            self.isLoaded = true
            if let saved, let cachedCatalog, selectionGen == threadSelectionGeneration, !isBusy, !isAwaitingConfirmation {
                if saved.thread != activeThreadId {
                    chatDatabase.clearJob(scope: jobScope)
                } else if isOffline || !hasConfiguredAPIKey {
                    currentJob = saved
                    resumePending = true
                    turnState = .failed(GeminiFailure(message: "Progress saved. Waiting for a connection or API key."))
                } else { try await restore(saved, catalog: cachedCatalog) }
            }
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
        if resumePending { Task { await resumeSavedWork() } }
        if case .failed(let failure) = turnState, failure.isUnauthorized {
            offerPendingRetry()
        }
    }

    public func clearAPIKey() throws {
        cancelCurrentTurn()
        try keychain.deleteGeminiAPIKey()
        validateCatalogKey()
        hasConfiguredAPIKey = false
    }

    /// Masked summary of the saved API key (e.g. `"AIza••••9f2K"`) for Settings status display.
    public var maskedAPIKeyHint: String? {
        guard hasConfiguredAPIKey,
              let key = (try? keychain.readGeminiAPIKey())?.trimmingCharacters(in: .whitespacesAndNewlines),
              !key.isEmpty
        else {
            return nil
        }
        if key.count <= 8 {
            return "Saved on this iPhone"
        }
        return "\(key.prefix(4))••••\(key.suffix(4))"
    }

    /// Returns true if the given chat owns any Temporary Preview version that has not yet been
    /// saved as a Vault Asset, so UI can warn before deleting the chat.
    public func hasUnsavedPreviews(inThreadId threadId: String) async -> Bool {
        if activeThreadId == threadId {
            return previewsByMaterialId.values.contains { material in
                material.threadId == threadId && material.versions.contains(where: { $0.savedAssetId == nil })
            }
        }
        guard let materials = try? await chatDatabase.loadPreviewMaterials(threadId: threadId) else {
            return false
        }
        return materials.contains { material in
            material.versions.contains(where: { $0.savedAssetId == nil })
        }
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

    private func runInitialTurn(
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

    private func appendPreviewMaterialId(_ materialId: String, toMessageId id: String) {
        guard let index = messages.firstIndex(where: { $0.id == id }) else { return }
        if !messages[index].previewMaterialIds.contains(materialId) {
            messages[index].previewMaterialIds.append(materialId)
        }
    }

    private func persistMessage(id: String, removeIfEmpty: Bool = true) async {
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
