import CubbyClient
import CubbyGemini
import Foundation
import Testing

struct PlanningChatTests {
    @Test func retryPreservesNewDraft() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "draft")
        defer { workspace.cleanup() }
        let (stream, reply) = AsyncThrowingStream<GeminiStreamEvent, Error>.makeStream()
        let transport = ScriptedGeminiTransport(turns: [.controlled(stream), .events([.textDelta("Done")])])
        let store = GeminiStore(
            client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: StubA4PdfRenderer(), chatDatabase: workspace.chatDatabase,
            retryPolicy: .immediate
        )
        await store.load()
        store.draftText = "Original"
        store.addAttachment(.init(mimeType: "image/jpeg", data: Data([1]), displayName: "first.jpg"))
        let send = Task { await store.sendDraft() }
        for _ in 0..<200 where transport.recordedRequests.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(transport.recordedRequests.count == 1)
        #expect(store.draftText.isEmpty)
        #expect(store.pendingAttachments.isEmpty)
        store.draftText = "New"
        reply.finish(throwing: GeminiTransportError.offline("Offline"))
        await send.value
        #expect(store.draftText == "New")
        await store.retryLastTurn()
        #expect(store.draftText == "New")
        #expect(store.messages.first?.text == "Original")
        #expect(store.messages.first?.attachments.count == 1)
    }
}

extension PlanningChatTests {
    @Test func catalogFiltersSpecializedModels() throws {
        let data = Data("""
            {"nextPageToken":"next","models":[
              {"name":"models/gemini-4-hydrogen","supportedGenerationMethods":["generateContent"]},
              {"name":"models/gemini-2.5-flash","supportedGenerationMethods":["generateContent"]},
              {"name":"models/gemini-2.5-flash-image","supportedGenerationMethods":["generateContent"]},
              {"name":"models/gemini-2.5-pro","supportedGenerationMethods":["embedContent"]},
              {"name":"models/gemma-3","supportedGenerationMethods":["generateContent"]}
            ]}
            """.utf8)
        let page = try URLSessionGeminiTransport.decodeModelPage(data)
        #expect(page.ids == ["gemini-4-hydrogen", "gemini-2.5-flash"])
        #expect(page.nextPageToken == "next")
    }
}

extension PlanningChatTests {
    @Test func selectionSurvivesRestartAndPreservesHistory() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "selection")
        defer { workspace.cleanup() }
        let transport = ScriptedGeminiTransport(turns: Array(repeating: .events([.textDelta("OK")]), count: 3))
        transport.models = ["gemini-4-hydrogen", "gemini-4-neon"]
        func open() async -> GeminiStore {
            let store = GeminiStore(
                client: workspace.client, transport: transport,
                keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
                pdfRenderer: StubA4PdfRenderer(), chatDatabase: workspace.chatDatabase
            )
            await store.load()
            return store
        }
        let store = await open()
        await store.refreshModels()
        #expect(store.modelTitle == "Hydrogen")
        await store.sendPrompt("First")
        let first = try #require(store.activeThreadId)
        await store.selectModel("gemini-4-neon")
        await store.renameModel("gemini-4-neon", nickname: "Coach")
        await store.sendPrompt("Follow up")
        #expect(transport.recordedRequests.last?.model == "gemini-4-neon")
        #expect(transport.recordedRequests.last?.contents.count == 3)
        store.startNewThread()
        #expect(store.modelTitle == "Coach")
        await store.sendPrompt("Second")
        await store.selectModel("gemini-4-hydrogen")
        transport.models = nil
        let reopened = await open()
        await reopened.refreshModels()
        #expect(reopened.availableModels.count == 2)
        #expect(reopened.modelTitle == "Hydrogen")
        await reopened.selectThread(first)
        #expect(reopened.modelTitle == "Coach")
        reopened.startNewThread()
        #expect(reopened.modelTitle == "Hydrogen")
    }
}

extension PlanningChatTests {
    @Test func unavailableModelRequiresExplicitReplacement() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "replacement")
        defer { workspace.cleanup() }
        let transport = ScriptedGeminiTransport(turns: [
            .fail(.httpStatus(404, "Gateway not found")),
            .fail(.httpStatus(404, "Model not found")), .events([.textDelta("OK")])
        ])
        let store = GeminiStore(
            client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: StubA4PdfRenderer(), chatDatabase: workspace.chatDatabase
        )
        await store.load()
        await store.refreshModels()
        #expect(!store.modelUnavailable)
        store.draftText = "Keep me"
        await store.sendDraft()
        #expect(!store.modelUnavailable)
        await store.retryLastTurn()
        #expect(store.modelUnavailable)
        transport.models = ["gemini-4-neon"]
        await store.refreshModels()
        await store.sendDraft()
        #expect(store.draftText == "Keep me")
        #expect(transport.recordedRequests.count == 2)
        await store.selectModel("gemini-4-neon")
        #expect(!store.modelUnavailable)
        await store.sendDraft()
        #expect(transport.recordedRequests.last?.model == "gemini-4-neon")
        #expect(store.messages.first?.text == "Keep me")
        transport.models = ["gemini-4-hydrogen", "gemini-4-neon"]
        await store.refreshModels()
        #expect(store.availableModels.contains("gemini-4-hydrogen"))
    }
}

extension PlanningChatTests {
    @Test func updatingKeyKeepsRetrySeparateFromIdenticalNewText() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "key-change")
        defer { workspace.cleanup() }
        let (stream, reply) = AsyncThrowingStream<GeminiStreamEvent, Error>.makeStream()
        let transport = ScriptedGeminiTransport(turns: [.controlled(stream), .events([.textDelta("OK")])])
        let store = GeminiStore(
            client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "old"),
            pdfRenderer: StubA4PdfRenderer(), chatDatabase: workspace.chatDatabase
        )
        await store.load()
        store.draftText = "Again"
        let send = Task { await store.sendDraft() }
        for _ in 0..<200 where transport.recordedRequests.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }
        store.draftText = "Again"
        reply.finish(throwing: GeminiTransportError.unauthorized("Expired"))
        await send.value
        try store.saveAPIKey("new")
        guard case .failed(let failure) = store.turnState, failure.isRetryable else {
            Issue.record("The failed message needs a retry button after replacing the key.")
            return
        }
        await store.retryLastTurn()
        #expect(store.draftText == "Again")
        #expect(transport.recordedRequests.last?.apiKey == "new")
    }
}

extension PlanningChatTests {
    @Test func stopBeforeFirstEventRestoresDraftAndRemovesProvisionalChat() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "early-stop")
        defer { workspace.cleanup() }
        let (stream, reply) = AsyncThrowingStream<GeminiStreamEvent, Error>.makeStream()
        let transport = ScriptedGeminiTransport(turns: [.controlled(stream)])
        let store = GeminiStore(
            client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: StubA4PdfRenderer(), chatDatabase: workspace.chatDatabase
        )
        await store.load()
        store.draftText = "Still needed"
        let send = Task { await store.sendDraft() }
        for _ in 0..<200 where transport.recordedRequests.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }
        store.cancelCurrentTurn()
        reply.finish()
        await send.value
        #expect(store.draftText == "Still needed")
        #expect(store.activeThreadId == nil)
        #expect(store.messages.isEmpty)
        #expect(try await workspace.chatDatabase.listThreads().isEmpty)
    }
}
