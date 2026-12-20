import CubbyClient
@testable import CubbyGemini
import Foundation
import os
import Testing

/// Pure `URLSessionGeminiTransport` wire-format protocol fixture (only for low-level HTTP/SSE
/// transport parsing unit tests, never for `GeminiStore` recovery tests).
private nonisolated final class TruncatedSSEAndInteractionFixture: URLProtocol {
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

/// Deterministic virtual clock for fast zero-sleep retry & Retry-After recovery tests.
private nonisolated final class VirtualRetryClock: Sendable {
    private let current: OSAllocatedUnfairLock<Date>

    init(start: Date = Date(timeIntervalSince1970: 1_776_000_000)) {
        self.current = OSAllocatedUnfairLock(initialState: start)
    }

    func now() -> Date {
        current.withLock { $0 }
    }

    func advance(by duration: Duration) {
        let seconds =
            Double(duration.components.seconds)
            + (Double(duration.components.attoseconds) / 1_000_000_000_000_000_000.0)
        current.withLock { $0 = $0.addingTimeInterval(seconds) }
    }
}

@Suite("Planning Chat Turn Engine & ADR-0021 Recovery")
struct GeminiRecoveryTests {
    private static func fastRecoveryPolicy(
        retryDelays: [TimeInterval] = [2, 5],
        pausesOnTransientFailure: Bool = true,
        clock: VirtualRetryClock = VirtualRetryClock(),
        recordedSleeps: OSAllocatedUnfairLock<[Duration]>? = nil
    ) -> GeminiRetryPolicy {
        GeminiRetryPolicy(
            retryDelays: retryDelays,
            jitterRange: 1.0...1.0,
            maxRetryAfterSeconds: 300,
            pausesOnTransientFailure: pausesOnTransientFailure,
            maxBackgroundPDFPolls: 20,
            pollInterval: { _ in .zero },
            sleep: { duration in
                try Task.checkCancellation()
                clock.advance(by: duration)
                recordedSleeps?.withLock { $0.append(duration) }
            },
            now: { clock.now() }
        )
    }

    // MARK: - Transport Wire-Protocol & Retry Policy Unit Tests

    @Test func `URLSessionGeminiTransport rejects truncated streams and parses background interaction responses`() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [TruncatedSSEAndInteractionFixture.self]
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }

        let live = URLSessionGeminiTransport(session: session)
        #expect(live.supportsBackgroundPDF)

        let request = GeminiStreamRequest(
            apiKey: "key", model: "test", systemInstruction: "", contents: [], tools: []
        )
        do {
            for try await event in live.streamGenerateContent(request) {
                #expect(event == .textDelta("partial"))
            }
            Issue.record("Truncated stream should fail as transient network loss")
        } catch {
            #expect(GeminiRetry.transient(error))
        }

        let id = try await live.startBackgroundPDF(apiKey: "key", model: "test", brief: "Worksheet")
        #expect(id == "saved-id")
        #expect(try await live.pollBackgroundPDF(apiKey: "key", interactionId: id) == .completed(Data("abc".utf8)))
        #expect(!URLSessionGeminiTransport.validInteractionID("../elsewhere"))
        #expect(
            try URLSessionGeminiTransport.interactionPDFResult(Data(#"{"status":"in_progress"}"#.utf8))
                == .inProgress
        )
        #expect(
            try URLSessionGeminiTransport.interactionPDFResult(
                Data(#"{"status":"completed","steps":[{"type":"model_output","result":"CUBBY_PDF:YWJj"}]}"#.utf8)
            ) == .missingPDF
        )
        #expect(throws: GeminiTransportError.self) {
            try URLSessionGeminiTransport.interactionPDFResult(Data(#"{"status":"failed"}"#.utf8))
        }
    }

    @Test func `retry policy respects Retry-After, classifies transient errors, and uses injectable sleeper`() async throws {
        let response = try #require(
            HTTPURLResponse(
                url: URLSessionGeminiTransport.defaultBaseURL,
                statusCode: 429,
                httpVersion: nil,
                headerFields: ["Retry-After": "90"]
            )
        )
        let delay = try #require(GeminiRetry.httpError(response, body: "") as? GeminiRetry.Delay)
        #expect(delay.until.timeIntervalSinceNow > 88)
        #expect(GeminiRetry.transient(URLError(.networkConnectionLost)))
        #expect(GeminiRetry.transient(GeminiTransportError.httpStatus(503, "")))
        #expect(!GeminiRetry.transient(URLError(.secureConnectionFailed)))
        #expect(!GeminiRetry.transient(GeminiTransportError.unauthorized("")))
        #expect(!GeminiRetry.transient(CancellationError()))

        let recordedSleeps = OSAllocatedUnfairLock<[Duration]>(initialState: [])
        let policy = Self.fastRecoveryPolicy(retryDelays: [2, 5], recordedSleeps: recordedSleeps)
        var attempts = 0
        var statuses: [String?] = []
        let value: String = try await GeminiRetry.run(
            policy: policy,
            status: { statuses.append($0) }
        ) {
            attempts += 1
            if attempts < 3 {
                throw GeminiTransportError.offline("Temporary drop")
            }
            return "recovered"
        }
        #expect(value == "recovered")
        #expect(attempts == 3)
        #expect(recordedSleeps.withLock { $0 } == [.seconds(2), .seconds(5)])
        #expect(statuses.contains("Reconnecting in 2 seconds…"))
        #expect(statuses.contains("Reconnecting in 5 seconds…"))
    }

    // MARK: - Background PDF Start, Poll, Restart Recovery, Fallbacks & Cancellation

    @Test func `background PDF starts, polls until complete, and creates a Temporary Preview without Vault Assets`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-bg-pdf-basic")
        defer { workspace.cleanup() }

        let pdfBytes = makeTestA4PDF(marker: "bg-pdf-v1")
        let pdfCall = GeminiFunctionCall(
            id: "pdf-1",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Shapes Sheet","brief":"Draw 3 circles.","filename":"shapes.pdf"}"#
        )
        let transport = ScriptedGeminiTransport(
            turns: [.events([.functionCall(pdfCall), .completed(finishReason: "STOP")])],
            supportsBackgroundPDF: true,
            backgroundStarts: [.interactionId("interaction-shapes-1")],
            backgroundPolls: [
                .result(.inProgress),
                .result(.inProgress),
                .result(.completed(pdfBytes)),
            ]
        )

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await store.load()
        await store.sendPrompt("Make a shapes worksheet")

        #expect(store.turnState == .idle)
        #expect(transport.startedBackgroundPDFs.count == 1)
        #expect(transport.startedBackgroundPDFs[0].model == GeminiDefaults.defaultPDFModel)
        #expect(transport.startedBackgroundPDFs[0].includeStdoutFallback == false)
        #expect(transport.polledInteractionIds == [
            "interaction-shapes-1", "interaction-shapes-1", "interaction-shapes-1",
        ])
        #expect(transport.pdfModels.isEmpty)

        // ADR-0018: preview-by-default owns the generated PDF without creating a Vault Asset.
        #expect(try await workspace.client.library().assets.isEmpty)
        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        let materialId = try #require(reply.previewMaterialIds.first)
        let version = try #require(store.previewMaterial(id: materialId)?.displayedVersion)
        #expect(try await store.previewPDFData(for: version) == pdfBytes)
        #expect(try await workspace.chatDatabase.loadJob(scope: store.jobScope) == nil)
    }

    @Test func `relaunch during background PDF polling reuses saved interaction ID without submitting twice`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-bg-pdf-resume")
        defer { workspace.cleanup() }

        let pdfBytes = makeTestA4PDF(marker: "relaunch-pdf")
        let pdfCall = GeminiFunctionCall(
            id: "pdf-resume-1",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Phonics Strips","brief":"Create phonics tracing strips.","filename":"phonics.pdf"}"#
        )

        // First launch: start succeeds, first poll fails transiently until paused.
        let firstTransport = ScriptedGeminiTransport(
            turns: [.events([.functionCall(pdfCall), .completed(finishReason: "STOP")])],
            supportsBackgroundPDF: true,
            backgroundStarts: [.interactionId("interaction-relaunch-42")],
            backgroundPolls: [
                .fail(.offline("Signal lost while polling")),
                .fail(.offline("Still offline")),
            ]
        )
        let clock = VirtualRetryClock()
        let policy = Self.fastRecoveryPolicy(retryDelays: [1], clock: clock)
        let firstStore = GeminiStore(
            client: workspace.client,
            transport: firstTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: policy
        )
        await firstStore.load()
        await firstStore.sendPrompt("Make phonics tracing strips")

        #expect(firstStore.resumePending)
        #expect(firstTransport.startedBackgroundPDFs.count == 1)
        let savedJob = try #require(try await workspace.chatDatabase.loadJob(scope: firstStore.jobScope))
        #expect(savedJob.interaction == "interaction-relaunch-42")

        // Simulated app relaunch: fresh GeminiStore instance loads the checkpoint and polls ONLY the saved ID!
        let secondTransport = ScriptedGeminiTransport(
            turns: [],
            supportsBackgroundPDF: true,
            backgroundStarts: [],
            backgroundPolls: [.result(.completed(pdfBytes))]
        )
        let reopened = GeminiStore(
            client: workspace.client,
            transport: secondTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: policy
        )
        await reopened.load()
        await reopened.waitForActiveTurn()

        #expect(reopened.turnState == .idle)
        #expect(secondTransport.startedBackgroundPDFs.isEmpty)
        #expect(secondTransport.polledInteractionIds == ["interaction-relaunch-42"])
        let reply = try #require(reopened.messages.last(where: { $0.role == .model }))
        let materialId = try #require(reply.previewMaterialIds.first)
        let version = try #require(reopened.previewMaterial(id: materialId)?.displayedVersion)
        #expect(try await reopened.previewPDFData(for: version) == pdfBytes)
        #expect(try await workspace.chatDatabase.loadJob(scope: reopened.jobScope) == nil)
    }

    @Test func `background PDF handles 404 model fallback, 400 unsupported fallback, and missingPDF stdout retry`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-bg-pdf-fallbacks")
        defer { workspace.cleanup() }

        let pdf1 = makeTestA4PDF(marker: "fallback-404")
        let pdf2 = makeTestA4PDF(marker: "fallback-stdout")
        let pdf3 = makeTestA4PDF(marker: "fallback-400-standard")

        let call1 = GeminiFunctionCall(
            id: "fb-1",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Sheet 1","brief":"Brief 1","filename":"s1.pdf"}"#
        )
        let call2 = GeminiFunctionCall(
            id: "fb-2",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Sheet 2","brief":"Brief 2","filename":"s2.pdf"}"#
        )
        let call3 = GeminiFunctionCall(
            id: "fb-3",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Sheet 3","brief":"Brief 3","filename":"s3.pdf"}"#
        )

        let transport = ScriptedGeminiTransport(
            turns: [
                .events([.functionCall(call1), .completed(finishReason: "STOP")]),
                .events([.functionCall(call2), .completed(finishReason: "STOP")]),
                .events([.functionCall(call3), .completed(finishReason: "STOP")]),
            ],
            supportsBackgroundPDF: true,
            backgroundStarts: [
                // Turn 1: Flash PDF model returns 404 -> falls back to chat model (`gemini-4-hydrogen`),
                // then poll returns .missingPDF -> retries once with includeStdoutFallback == true!
                .fail(.httpStatus(404, "Model not found")),
                .interactionId("int-hydrogen-1"),
                .interactionId("int-hydrogen-stdout-1"),
                // Turn 2: Flash still 404 -> falls back to `gemini-4-hydrogen`, which is now remembered
                // in session so includeStdoutFallback is true on the FIRST attempt!
                .fail(.httpStatus(404, "Model not found")),
                .interactionId("int-hydrogen-stdout-2"),
                // Turn 3: Flash returns 400 "not support" -> falls back directly to standard generatePDF!
                .fail(.httpStatus(400, "Background mode is not supported for this request")),
            ],
            backgroundPolls: [
                .result(.missingPDF),
                .result(.completed(pdf1)),
                .result(.completed(pdf2)),
            ],
            standardPDFResults: [
                .data(pdf3),
            ]
        )

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await store.load()

        await store.sendPrompt("Make sheet 1")
        #expect(store.turnState == .idle)
        #expect(transport.startedBackgroundPDFs.count == 3)
        #expect(transport.startedBackgroundPDFs[0].model == GeminiDefaults.defaultPDFModel)
        #expect(transport.startedBackgroundPDFs[1].model == GeminiDefaults.defaultModel)
        #expect(transport.startedBackgroundPDFs[1].includeStdoutFallback == false)
        #expect(transport.startedBackgroundPDFs[2].model == GeminiDefaults.defaultModel)
        #expect(transport.startedBackgroundPDFs[2].includeStdoutFallback == true)

        await store.sendPrompt("Make sheet 2")
        #expect(store.turnState == .idle)
        #expect(transport.startedBackgroundPDFs.count == 5)
        #expect(transport.startedBackgroundPDFs[4].model == GeminiDefaults.defaultModel)
        #expect(transport.startedBackgroundPDFs[4].includeStdoutFallback == true)

        await store.sendPrompt("Make sheet 3")
        #expect(store.turnState == .idle)
        #expect(transport.pdfModels == [GeminiDefaults.defaultPDFModel])
    }

    @Test func `background PDF falls back to standard generatePDF when 404 model restart returns 400 unsupported`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-bg-pdf-404-400")
        defer { workspace.cleanup() }

        let pdfBytes = makeTestA4PDF(marker: "fallback-404-then-400-standard")
        let pdfCall = GeminiFunctionCall(
            id: "fb-404-400",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Fallback Sheet","brief":"Draw 4 triangles.","filename":"triangles.pdf"}"#
        )
        let transport = ScriptedGeminiTransport(
            turns: [.events([.functionCall(pdfCall), .completed(finishReason: "STOP")])],
            supportsBackgroundPDF: true,
            backgroundStarts: [
                .fail(.httpStatus(404, "Model not found")),
                .fail(.httpStatus(400, "Background mode is not supported for this model")),
            ],
            standardPDFResults: [.data(pdfBytes)]
        )

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await store.load()
        await store.sendPrompt("Make a triangles worksheet")

        #expect(store.turnState == .idle)
        #expect(transport.startedBackgroundPDFs.map(\.model) == [
            GeminiDefaults.defaultPDFModel,
            GeminiDefaults.defaultModel,
        ])
        #expect(transport.polledInteractionIds.isEmpty)
        #expect(transport.pdfModels == [GeminiDefaults.defaultModel])
        #expect(try await workspace.client.library().assets.isEmpty)
        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        let materialId = try #require(reply.previewMaterialIds.first)
        let version = try #require(store.previewMaterial(id: materialId)?.displayedVersion)
        #expect(try await store.previewPDFData(for: version) == pdfBytes)
        #expect(try await workspace.chatDatabase.loadJob(scope: store.jobScope) == nil)
    }

    @Test func `cancelling a background PDF cancels the remote interaction and stays cancelled after reopen`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-bg-pdf-cancel")
        defer { workspace.cleanup() }

        let pdfCall = GeminiFunctionCall(
            id: "pdf-cancel",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Cancel Me","brief":"Shapes","filename":"cancel.pdf"}"#
        )
        let transport = ScriptedGeminiTransport(
            turns: [.events([.functionCall(pdfCall), .completed(finishReason: "STOP")])],
            supportsBackgroundPDF: true,
            backgroundStarts: [.interactionId("interaction-cancel-99")],
            backgroundPolls: [.hang]
        )

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await store.load()

        let sending = Task { @MainActor in
            await store.sendPrompt("Make a worksheet")
        }
        for _ in 0..<200 {
            if transport.polledInteractionIds.contains("interaction-cancel-99") { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(transport.polledInteractionIds == ["interaction-cancel-99"])

        store.cancelCurrentTurn()
        await sending.value

        // Wait briefly for the fire-and-forget cancelBackgroundPDF Task to record the cancellation.
        for _ in 0..<100 where transport.cancelledInteractionIds.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(transport.cancelledInteractionIds == ["interaction-cancel-99"])
        #expect(try await workspace.chatDatabase.loadJob(scope: store.jobScope) == nil)

        // Reopen Cubby -> must remain cleanly idle with zero restarted polls or starts!
        let reopenedTransport = ScriptedGeminiTransport(turns: [], supportsBackgroundPDF: true)
        let reopened = GeminiStore(
            client: workspace.client,
            transport: reopenedTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await reopened.load()
        await reopened.waitForActiveTurn()
        #expect(reopened.turnState == .idle)
        #expect(reopenedTransport.startedBackgroundPDFs.isEmpty)
        #expect(reopenedTransport.polledInteractionIds.isEmpty)
    }

    // MARK: - ADR-0021 Privacy Routing Invariants

    @Test func `classroom tool history and Unsorted Note prompts skip background stored PDF generation`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-privacy-routing")
        defer { workspace.cleanup() }

        let pdfBytes = makeTestA4PDF(marker: "private-standard-pdf")
        let rosterCall = GeminiFunctionCall(
            id: "roster-1",
            name: "get_classroom_roster",
            argumentsJSON: "{}"
        )
        let pdfCall1 = GeminiFunctionCall(
            id: "pdf-priv-1",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Roster Sheet","brief":"Classroom sheet","filename":"roster.pdf"}"#
        )
        let pdfCall2 = GeminiFunctionCall(
            id: "pdf-priv-2",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Notes Sheet","brief":"Notes sheet","filename":"notes.pdf"}"#
        )

        let transport = ScriptedGeminiTransport(
            turns: [
                // Thread 1: reads classroom roster first, then generates a PDF -> MUST skip stored background API!
                .events([.functionCall(rosterCall), .completed(finishReason: "STOP")]),
                .events([.functionCall(pdfCall1), .completed(finishReason: "STOP")]),
                // Thread 2: prompt mentions Unsorted Note -> MUST skip stored background API!
                .events([.functionCall(pdfCall2), .completed(finishReason: "STOP")]),
            ],
            supportsBackgroundPDF: true,
            backgroundStarts: [],
            backgroundPolls: [],
            standardPDFResults: [.data(pdfBytes), .data(pdfBytes)]
        )

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await store.load()

        // 1. Classroom tool history thread
        await store.sendPrompt("Check my class roster then make a worksheet")
        #expect(store.turnState == .idle)
        #expect(transport.startedBackgroundPDFs.isEmpty)
        #expect(transport.pdfModels.count == 1)

        // 2. Unsorted Note prompt thread
        store.startNewThread()
        await store.sendPrompt("Turn this Unsorted Note into a parent handout PDF")
        #expect(store.turnState == .idle)
        #expect(transport.startedBackgroundPDFs.isEmpty)
        #expect(transport.pdfModels.count == 2)
    }

    // MARK: - Restart Recovery, Uncertain Mutations, Destructive Confirmation & Preview Refinement

    @Test func `restart skips completed tools, preserves model and thoughtSignature, and blocks uncertain mutations`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-restart-tools")
        defer { workspace.cleanup() }

        let transport = ScriptedGeminiTransport(turns: [
            .events([.textDelta("Ready"), .completed(finishReason: "STOP")]),
        ])
        let db = workspace.chatDatabase
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: db,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await store.load()
        let thread = try await db.createThread(title: "Worksheet")
        let call = GeminiFunctionCall(
            id: "1", name: "create_lesson", argumentsJSON: "{}", thoughtSignature: "signature"
        )
        let contents = [GeminiContentTurn(role: .model, parts: [.functionCall(call)])]
        let response = GeminiMessagePart.functionResponse(
            .init(id: "1", name: "create_lesson", responseJSON: "{}")
        )
        var job = GeminiJob(
            request: "resume",
            thread: thread.id,
            model: "original",
            guidance: "",
            stage: .tools([], [response]),
            user: GeminiChatMessage(threadId: thread.id, role: .user, text: "Create"),
            assistant: GeminiChatMessage(threadId: thread.id, role: .model, text: ""),
            contents: contents
        )
        try await db.saveJob(job, scope: store.jobScope)

        await store.load()
        await store.waitForActiveTurn()
        #expect(transport.recordedRequests.count == 1)
        #expect(transport.recordedRequests.first?.model == "original")
        #expect(
            transport.recordedRequests.first?.contents
                == contents + [.init(role: .tool, parts: [response])]
        )
        #expect(store.messages.map(\.text) == ["Create", "Ready"])
        #expect(try await db.loadJob(scope: store.jobScope) == nil)

        // Uncertain write mutation must NEVER auto-repeat on restart!
        job.stage = .uncertain("create_lesson")
        try await db.saveJob(job, scope: store.jobScope)
        await store.load()
        guard case .failed(let failure) = store.turnState else {
            Issue.record("Expected non-retryable review failure for uncertain mutation")
            return
        }
        #expect(!failure.isRetryable)
        #expect(transport.recordedRequests.count == 1)
    }

    @Test func `interrupted destructive confirmation rebuilds gate on reopen and waits for explicit approval`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-confirm-recovery")
        defer { workspace.cleanup() }

        let todo = try await workspace.client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Buy colored chalk",
                notes: "Art corner",
                dueDate: "2026-04-22",
                eventId: nil
            )
        )
        let deleteCall = GeminiFunctionCall(
            id: "del-rec-1",
            name: "delete_calendar_todo",
            argumentsJSON: #"{"id":"\#(todo.id)"}"#
        )

        // First launch: model requests destructive delete -> pauses for confirmation (checkpoint persists!).
        let firstTransport = ScriptedGeminiTransport(turns: [
            .events([.functionCall(deleteCall), .completed(finishReason: "STOP")]),
        ])
        let firstStore = GeminiStore(
            client: workspace.client,
            transport: firstTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await firstStore.load()
        await firstStore.sendPrompt("Delete the colored chalk todo")
        #expect(firstStore.isAwaitingConfirmation)
        #expect(try await workspace.chatDatabase.loadJob(scope: firstStore.jobScope) != nil)

        // App restarts before teacher taps Confirm -> reopened store MUST re-apply confirmation gate!
        let secondTransport = ScriptedGeminiTransport(turns: [
            .events([.textDelta("Removed the colored chalk todo."), .completed(finishReason: "STOP")]),
        ])
        let reopened = GeminiStore(
            client: workspace.client,
            transport: secondTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
        )
        await reopened.load()
        await reopened.waitForActiveTurn()

        guard case .awaitingConfirmation(let pending) = reopened.turnState else {
            Issue.record("Expected awaitingConfirmation after restart, got \(reopened.turnState)")
            return
        }
        #expect(pending.toolName == "delete_calendar_todo")
        #expect(pending.affectedItems.contains(where: { $0.contains("Buy colored chalk") }))

        // Todo must STILL exist in real Vault prior to explicit confirmation!
        let beforeConfirm = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(beforeConfirm.todos.contains(where: { $0.id == todo.id }))

        // Explicit confirmation executes deletion and completes the turn!
        await reopened.confirmPendingToolCall()
        #expect(reopened.turnState == .idle)
        let afterConfirm = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(!afterConfirm.todos.contains(where: { $0.id == todo.id }))
        #expect(reopened.messages.last?.text == "Removed the colored chalk todo.")
        #expect(try await workspace.chatDatabase.loadJob(scope: reopened.jobScope) == nil)
    }

    @Test func `transient exhaustion pauses checkpointed round and resumeSavedWork completes without duplicating tools`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-transient-pause")
        defer { workspace.cleanup() }

        let overviewCall = GeminiFunctionCall(id: "ov-1", name: "get_vault_overview", argumentsJSON: "{}")
        let transport = ScriptedGeminiTransport(turns: [
            // Round 0 succeeds and executes get_vault_overview
            .events([.functionCall(overviewCall), .completed(finishReason: "STOP")]),
            // Round 1 fails transiently twice (exhausting 1 retry) -> pauses checkpointed job!
            .fail(.offline("Brief elevator drop")),
            .fail(.offline("Still in elevator")),
            // Resume succeeds on Round 1 without re-running get_vault_overview
            .events([.textDelta("Back online with your overview!"), .completed(finishReason: "STOP")]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy(retryDelays: [2])
        )
        await store.load()
        await store.sendPrompt("Check my Vault overview")

        #expect(store.resumePending)
        #expect(store.hasActiveRequest)
        guard case .failed(let pausedFailure) = store.turnState else {
            Issue.record("Expected paused failure banner, got \(store.turnState)")
            return
        }
        #expect(pausedFailure.message.contains("Progress saved"))

        await store.resumeSavedWork()
        await store.waitForActiveTurn()

        #expect(store.turnState == .idle)
        #expect(!store.resumePending)
        #expect(store.messages.last?.text == "Back online with your overview!")
        #expect(store.messages.last?.toolActivities.count == 1)
        #expect(transport.recordedRequests.count == 4)
    }

    @Test func `preview refinement interrupted during polling resumes on reopen with exactly one new version`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-refine-recovery")
        defer { workspace.cleanup() }

        let v1Bytes = makeTestA4PDF(marker: "v1")
        let v2Bytes = makeTestA4PDF(marker: "v2-refined")
        let pdfCall = GeminiFunctionCall(
            id: "ref-pdf-1",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Letter Tracing","brief":"Trace A to D","filename":"letters.pdf"}"#
        )

        let firstTransport = ScriptedGeminiTransport(
            turns: [.events([.functionCall(pdfCall), .completed(finishReason: "STOP")])],
            supportsBackgroundPDF: true,
            backgroundStarts: [
                .interactionId("int-v1"),
                .interactionId("int-v2-refine"),
            ],
            backgroundPolls: [
                .result(.completed(v1Bytes)),
                // V2 refinement polling loses connection -> pauses checkpointed .version job!
                .fail(.offline("Locked phone lost Wi-Fi")),
                .fail(.offline("Still offline")),
            ]
        )

        let clock = VirtualRetryClock()
        let policy = Self.fastRecoveryPolicy(retryDelays: [1], clock: clock)
        let store = GeminiStore(
            client: workspace.client,
            transport: firstTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: policy
        )
        await store.load()
        await store.sendPrompt("Make a letter tracing worksheet")

        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        let materialId = try #require(reply.previewMaterialIds.first)
        #expect(store.previewMaterial(id: materialId)?.versions.count == 1)

        // Refine V1 -> pauses during polling with interaction ID saved.
        await store.refinePreview(materialId: materialId, instructions: "Make letters bigger")
        #expect(store.resumePending)
        let saved = try #require(try await workspace.chatDatabase.loadJob(scope: store.jobScope))
        #expect(saved.interaction == "int-v2-refine")

        // Reopen -> retrieves the exact same interaction and appends V2 once!
        let secondTransport = ScriptedGeminiTransport(
            turns: [],
            supportsBackgroundPDF: true,
            backgroundStarts: [],
            backgroundPolls: [.result(.completed(v2Bytes))]
        )
        let reopened = GeminiStore(
            client: workspace.client,
            transport: secondTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: policy
        )
        await reopened.load()
        await reopened.waitForActiveTurn()

        #expect(reopened.turnState == .idle)
        #expect(secondTransport.startedBackgroundPDFs.isEmpty)
        #expect(secondTransport.polledInteractionIds == ["int-v2-refine"])
        let material = try #require(reopened.previewMaterial(id: materialId))
        #expect(material.versions.count == 2)
        #expect(material.displayedVersion?.sourceLabel == "Refined from V1")
        let displayed = try #require(material.displayedVersion)
        #expect(try await reopened.previewPDFData(for: displayed) == v2Bytes)
    }

    // MARK: - iOS Background Task Lifecycle & Expiration Hygiene

    @Test @MainActor func `continued task reports progress, handles late launches, and avoids false failures`() async throws {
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
        for _ in 0..<200 where handle1.progressUpdates.count <= beforeTicks {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(handle1.progressUpdates.count > beforeTicks)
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

    @Test @MainActor func `background expiration pauses checkpointed turn without reporting Task Failed and resumes cleanly`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-bg-expire")
        defer { workspace.cleanup() }

        let driver = StubGeminiBackgroundDriver(isApplicationActive: true)
        let call = GeminiFunctionCall(id: "1", name: "get_vault_overview", argumentsJSON: "{}")
        let transport = ScriptedGeminiTransport(turns: [
            .events([.functionCall(call), .completed(finishReason: "STOP")]),
            .hangAfterFirstEvent(.textDelta("Partial")),
            .events([.textDelta("Done"), .completed(finishReason: "STOP")]),
        ])
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "secret"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            retryPolicy: Self.fastRecoveryPolicy()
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
        #expect(store.background.step == .thinking)
        #expect(store.messages.last?.toolActivities.first?.succeeded == true)

        let handle = driver.launchLatest()
        // Simulate iOS expiring the BGContinuedProcessingTask while the phone is locked.
        handle.simulateExpiration()
        await sending.value

        // Checkpointed pause must NOT report `setTaskCompleted(success: false)` ("Task Failed").
        #expect(handle.completedOutcomes == [true])
        #expect(store.background.step == nil)
        #expect(store.resumePending)

        // Resuming while still locked falls back silently without submitting a second continued task.
        driver.isApplicationActive = false
        await store.resumeSavedWork()
        await store.waitForActiveTurn()
        #expect(driver.submittedIdentifiers.count == 1)
        #expect(driver.fallbackStartCount == 1)
        #expect(driver.fallbackEndCount == 1)
        #expect(store.messages.last?.text == "Done")
        #expect(store.messages.last?.toolActivities.count == 1)
        #expect(transport.recordedRequests.count == 3)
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
