import CubbyClient
@testable import CubbyGemini
import Foundation
import Testing

private nonisolated final class InteractionProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url else { return }
        let body: String
        switch (request.httpMethod, url.path) {
        case ("GET", "/v1beta/interactions/saved-id"):
            #expect(request.value(forHTTPHeaderField: "Api-Revision") == "2026-05-20")
            body = #"{"status":"completed","steps":[{"type":"code_execution_result","result":"CUBBY_PDF:YWJj"}]}"#
        case ("POST", "/v1beta/interactions"):
            body = #"{"id":"saved-id","status":"in_progress"}"#
        default:
            body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}]}\n\n"
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

struct GeminiRecoveryTests {
    @Test func interruptedStreamNeverCompletesAndOnlySandboxResultsAreAccepted() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [InteractionProtocol.self]
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let live = URLSessionGeminiTransport(session: session)
        let request = GeminiStreamRequest(apiKey: "key", model: "test", systemInstruction: "", contents: [], tools: [])
        do {
            for try await event in live.streamGenerateContent(request) {
                #expect(event == .textDelta("partial"))
            }
            Issue.record("Truncated stream succeeded")
        } catch { #expect(GeminiRetry.transient(error)) }
        let id = try await live.startPDF(apiKey: "key", model: "test", brief: "Worksheet")
        #expect(try await live.readPDF(apiKey: "key", id: id) == Data("abc".utf8))
        #expect(!URLSessionGeminiTransport.validInteractionID("../elsewhere"))
        #expect(try URLSessionGeminiTransport.interactionPDF(Data(#"{"status":"in_progress"}"#.utf8)) == nil)
        for json in [
            #"{"status":"failed"}"#,
            #"{"status":"completed","steps":[{"type":"model_output","result":"CUBBY_PDF:YWJj"}]}"#
        ] {
            #expect(throws: GeminiTransportError.self) { try URLSessionGeminiTransport.interactionPDF(Data(json.utf8)) }
        }
    }

    @Test func retryPolicyRespectsServerDelayAndRejectsPermanentFailures() throws {
        let response = try #require(HTTPURLResponse(url: URLSessionGeminiTransport.defaultBaseURL,
            statusCode: 429, httpVersion: nil, headerFields: ["Retry-After": "90"]))
        let delay = try #require(GeminiRetry.httpError(response, body: "") as? GeminiRetry.Delay)
        #expect(delay.until.timeIntervalSinceNow > 88)
        #expect(GeminiRetry.transient(URLError(.networkConnectionLost)))
        #expect(GeminiRetry.transient(GeminiTransportError.httpStatus(503, "")))
        #expect(!GeminiRetry.transient(URLError(.secureConnectionFailed)))
        #expect(!GeminiRetry.transient(GeminiTransportError.unauthorized("")))
        #expect(!GeminiRetry.transient(CancellationError()))
    }

    @Test func restartSkipsCompletedToolsAndRejectsUncertainMutation() async throws {
        let workspace = try await GeminiTestWorkspace.create()
        defer { workspace.cleanup() }
        let transport = ScriptedGeminiTransport(turns: [.events([.textDelta("Ready"), .completed(finishReason: "STOP")])])
        let db = workspace.chatDatabase
        let store = GeminiStore(client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"), pdfRenderer: StubA4PdfRenderer(), chatDatabase: db)
        await store.load()
        let thread = try await db.createThread(title: "Worksheet")
        let call = GeminiFunctionCall(id: "1", name: "create_lesson", argumentsJSON: "{}", thoughtSignature: "signature")
        let contents = [GeminiContentTurn(role: .model, parts: [.functionCall(call)])]
        let response = GeminiMessagePart.functionResponse(.init(id: "1", name: "create_lesson", responseJSON: "{}"))
        var job = GeminiJob(request: "resume", thread: thread.id, model: "original", guidance: "",
            stage: .tools([], [response]),
            user: GeminiChatMessage(threadId: thread.id, role: .user, text: "Create"),
            assistant: GeminiChatMessage(threadId: thread.id, role: .model, text: ""),
            contents: contents)
        try await db.saveJob(job, scope: store.jobScope)
        await store.load()
        await store.activeTask?.value
        #expect(transport.recordedRequests.count == 1)
        #expect(transport.recordedRequests.first?.model == "original")
        #expect(transport.recordedRequests.first?.contents == contents + [.init(role: .tool, parts: [response])])
        #expect(store.messages.map(\.text) == ["Create", "Ready"])
        #expect(try await db.loadJob(scope: store.jobScope) == nil)
        job.stage = .uncertain("create_lesson")
        try await db.saveJob(job, scope: store.jobScope)
        await store.load()
        guard case .failed(let failure) = store.turnState else { Issue.record("Expected review"); return }
        #expect(!failure.isRetryable)
        #expect(transport.recordedRequests.count == 1)
    }
}

extension GeminiRecoveryTests {
    @Test func lockedPDFResumesByIDAndClassroomThreadsStayOnStandardPath() async throws {
        let workspace = try await GeminiTestWorkspace.create()
        defer { workspace.cleanup() }
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [InteractionProtocol.self]
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let db = workspace.chatDatabase
        let store = GeminiStore(client: workspace.client, transport: URLSessionGeminiTransport(session: session),
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"), pdfRenderer: StubA4PdfRenderer(), chatDatabase: db)
        await store.load()
        let thread = try await db.createThread(title: "Worksheet")
        let call = GeminiFunctionCall(name: "generate_pdf_asset", argumentsJSON: "{}")
        let job = GeminiJob(request: "pdf", thread: thread.id, model: GeminiDefaults.defaultModel, guidance: "",
            stage: .tools([call], []), interaction: "saved-id")
        store.activeRequestId = job.request
        try await store.checkpoint(job)
        let bytes = try await store.makePDF(apiKey: "secret", brief: "Shapes", generation: store.turnGeneration)
        #expect(bytes == Data("abc".utf8))
        store.finishJob()
        #expect(try await db.loadJob(scope: store.jobScope) == nil)
        store.messages = [GeminiChatMessage(threadId: thread.id, role: .model, text: "", toolActivities: [
            ToolActivitySummary(toolName: "get_classroom_roster", displayLabel: "Roster", durationMilliseconds: 1, succeeded: true)
        ])]
        #expect(store.classroomThread)
    }

    @Test func generalPDFStartsAutomaticallyAndSavesInteractionID() async throws {
        let workspace = try await GeminiTestWorkspace.create()
        defer { workspace.cleanup() }
        let db = workspace.chatDatabase
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [InteractionProtocol.self]
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let store = GeminiStore(client: workspace.client, transport: URLSessionGeminiTransport(session: session),
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"), pdfRenderer: StubA4PdfRenderer(), chatDatabase: db)
        await store.load()
        let thread = try await db.createThread(title: "Worksheet")
        store.activeRequestId = "pdf"
        try await store.checkpoint(GeminiJob(request: "pdf", thread: thread.id, model: GeminiDefaults.defaultModel,
            guidance: "", stage: .tools([], [])))
        let bytes = try await store.makePDF(apiKey: "secret", brief: "Shapes", generation: store.turnGeneration)
        #expect(bytes == Data("abc".utf8))
        #expect(try await db.loadJob(scope: store.jobScope)?.interaction == "saved-id")
        store.finishJob()
    }

    @Test func backgroundCoversVaultRoundAndResumesAfterExpiry() async throws {
        let workspace = try await GeminiTestWorkspace.create()
        defer { workspace.cleanup() }
        let call = GeminiFunctionCall(id: "1", name: "get_vault_overview", argumentsJSON: "{}")
        let transport = ScriptedGeminiTransport(turns: [
            .events([.functionCall(call), .completed(finishReason: "STOP")]),
            .hangAfterFirstEvent(.textDelta("Partial")),
            .events([.textDelta("Ready"), .completed(finishReason: "STOP")])
        ])
        let store = GeminiStore(client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"), pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase)
        await store.load()
        let sending = Task { @MainActor in await store.sendPrompt("Check the Vault") }
        for _ in 0..<500 {
            if store.messages.last?.text == "Partial" { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(store.background.step == .thinking)
        #expect(store.messages.last?.toolActivities.first?.succeeded == true)
        store.pauseJob()
        await sending.value
        #expect(store.background.step == nil)
        #expect(store.resumePending)
        await store.resumeSavedWork()
        #expect(store.background.step == .thinking)
        await store.activeTask?.value
        #expect(store.background.step == nil)
        #expect(store.messages.last?.text == "Ready")
        #expect(store.messages.last?.toolActivities.count == 1)
        #expect(transport.recordedRequests.count == 3)
    }

    @Test @MainActor func continuedTaskReportsProgressAndAvoidsFalseFailureNotifications() async throws {
        let driver = StubGeminiBackgroundDriver(isApplicationActive: true)
        let background = GeminiBackground(
            driver: driver,
            bundleIdentifierProvider: { "com.cubby.test" },
            heartbeatInterval: .milliseconds(20)
        )

        // 1. Active turn: launch, advance, heartbeat ticks, then finish cleanly.
        background.begin {}
        #expect(driver.submittedIdentifiers.count == 1)
        let handle1 = driver.launchLatest()
        background.advance(to: .generating)
        let beforeTicks = handle1.progressUpdates.count
        try await Task.sleep(for: .milliseconds(75))
        #expect(handle1.progressUpdates.count > beforeTicks)
        // Progress strictly increases and stays below 100% until completion.
        for pair in zip(handle1.progressUpdates, handle1.progressUpdates.dropFirst()) {
            #expect(pair.1.completed > pair.0.completed)
            #expect(pair.1.completed < pair.1.total)
        }
        background.end(success: true)
        #expect(handle1.completedOutcomes == [true])

        // 2. Late launchHandler arriving AFTER end(success: true) must NOT report failure.
        background.begin {}
        #expect(driver.submittedIdentifiers.count == 2)
        background.end(success: true)
        let lateHandle = driver.launchLatest()
        #expect(lateHandle.completedOutcomes == [true])

        // 3. When app is locked/backgrounded (inactive), never submit BGContinuedProcessingTask.
        driver.isApplicationActive = false
        background.begin {}
        #expect(driver.submittedIdentifiers.count == 2)
        #expect(driver.fallbackStartCount == 1)
        background.end(success: true)
        #expect(driver.fallbackEndCount == 1)
    }

    @Test @MainActor func lockedPDFExpirationPausesWithoutReportingTaskFailed() async throws {
        let workspace = try await GeminiTestWorkspace.create()
        defer { workspace.cleanup() }
        let driver = StubGeminiBackgroundDriver(isApplicationActive: true)
        let call = GeminiFunctionCall(id: "1", name: "get_vault_overview", argumentsJSON: "{}")
        let transport = ScriptedGeminiTransport(turns: [
            .events([.functionCall(call), .completed(finishReason: "STOP")]),
            .hangAfterFirstEvent(.textDelta("Partial")),
            .events([.textDelta("Done"), .completed(finishReason: "STOP")])
        ])
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        store.background = GeminiBackground(
            driver: driver,
            bundleIdentifierProvider: { "com.cubby.test" },
            heartbeatInterval: .seconds(60)
        )
        await store.load()

        let sending = Task { @MainActor in await store.sendPrompt("Generate worksheet") }
        for _ in 0..<500 {
            if store.messages.last?.text == "Partial" { break }
            try await Task.sleep(for: .milliseconds(10))
        }

        let handle = driver.launchLatest()
        // Simulate iOS expiring the BGContinuedProcessingTask while the phone is locked.
        handle.simulateExpiration()
        await sending.value

        // Checkpointed pause must NOT report `setTaskCompleted(success: false)` ("Task Failed").
        #expect(handle.completedOutcomes == [true])
        #expect(store.resumePending)

        // Resuming while still locked falls back silently without submitting a second continued task.
        driver.isApplicationActive = false
        await store.resumeSavedWork()
        await store.activeTask?.value
        #expect(driver.submittedIdentifiers.count == 1)
        #expect(driver.fallbackStartCount == 1)
        #expect(driver.fallbackEndCount == 1)
        #expect(store.messages.last?.text == "Done")
    }
}

@MainActor
private final class StubContinuedTaskHandle: GeminiContinuedTaskHandle {
    struct ProgressUpdate: Equatable {
        let completed: Int64
        let total: Int64
        let subtitle: String
    }

    private(set) var progressUpdates: [ProgressUpdate] = []
    private(set) var completedOutcomes: [Bool] = []
    private var expirationHandler: (@MainActor () -> Void)?

    func updateProgress(completed: Int64, total: Int64, subtitle: String) {
        progressUpdates.append(ProgressUpdate(completed: completed, total: total, subtitle: subtitle))
    }

    func setExpirationHandler(_ handler: @escaping @MainActor () -> Void) {
        expirationHandler = handler
    }

    func complete(success: Bool) {
        completedOutcomes.append(success)
    }

    func simulateExpiration() {
        expirationHandler?()
    }
}

@MainActor
private final class StubGeminiBackgroundDriver: GeminiBackgroundDriver {
    var isApplicationActive: Bool
    private(set) var submittedIdentifiers: [String] = []
    private(set) var cancelledIdentifiers: [String] = []
    private(set) var fallbackStartCount = 0
    private(set) var fallbackEndCount = 0
    private var pendingLaunches: [@MainActor (any GeminiContinuedTaskHandle) -> Void] = []

    init(isApplicationActive: Bool) {
        self.isApplicationActive = isApplicationActive
    }

    func submitContinuedTask(
        identifier: String,
        title: String,
        subtitle: String,
        onLaunch: @escaping @MainActor (any GeminiContinuedTaskHandle) -> Void
    ) -> Bool {
        submittedIdentifiers.append(identifier)
        pendingLaunches.append(onLaunch)
        return true
    }

    func cancelContinuedTask(identifier: String) {
        cancelledIdentifiers.append(identifier)
    }

    func beginFallbackTask(name: String, onExpire: @escaping @MainActor () -> Void) -> (() -> Void)? {
        fallbackStartCount += 1
        return { [weak self] in
            self?.fallbackEndCount += 1
        }
    }

    @discardableResult
    func launchLatest() -> StubContinuedTaskHandle {
        let handle = StubContinuedTaskHandle()
        let launch = pendingLaunches.removeLast()
        launch(handle)
        return handle
    }
}
