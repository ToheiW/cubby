import CubbyClient
import CubbyGemini
import Foundation
import os

/// Per-test isolated workspace backed by the real `CubbyCore.xcframework` (`CubbyClient` +
/// `McpMode::EmbeddedMobile`) and an isolated local `GeminiChatDatabase`.
nonisolated struct GeminiTestWorkspace: Sendable {
    let rootURL: URL
    let storage: PrivateVaultStorage
    let client: CubbyClient
    let chatDatabase: GeminiChatDatabase

    static func create(prefix: String = "cubby-gemini-test") async throws -> GeminiTestWorkspace {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(prefix)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let storage = PrivateVaultStorage(baseDirectoryURL: root)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        let chatDatabase = try GeminiChatDatabase(storage: storage)
        return GeminiTestWorkspace(
            rootURL: root,
            storage: storage,
            client: client,
            chatDatabase: chatDatabase
        )
    }

    func cleanup() {
        try? FileManager.default.removeItem(at: rootURL)
    }
}

/// Thread-safe in-memory `KeychainStore` test double (thin OS port stub only).
nonisolated final class InMemoryGeminiKeychainStore: KeychainStore {
    private struct Storage: Sendable {
        var geminiAPIKey: String?
        var pairedMacCredentials: PairedMacCredentials?
    }

    private let storage: OSAllocatedUnfairLock<Storage>

    init(initialAPIKey: String? = nil) {
        self.storage = OSAllocatedUnfairLock(
            initialState: Storage(geminiAPIKey: initialAPIKey, pairedMacCredentials: nil)
        )
    }

    func readGeminiAPIKey() throws -> String? {
        storage.withLock { $0.geminiAPIKey }
    }

    func writeGeminiAPIKey(_ apiKey: String) throws {
        storage.withLock { $0.geminiAPIKey = apiKey }
    }

    func deleteGeminiAPIKey() throws {
        storage.withLock { $0.geminiAPIKey = nil }
    }

    func readPairedMacCredentials() throws -> PairedMacCredentials? {
        storage.withLock { $0.pairedMacCredentials }
    }

    func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws {
        storage.withLock { $0.pairedMacCredentials = credentials }
    }

    func deletePairedMacCredentials() throws {
        storage.withLock { $0.pairedMacCredentials = nil }
    }
}

/// Scripted action for a single `GeminiTransport.streamGenerateContent` call.
nonisolated enum ScriptedGeminiTurn: Sendable {
    case controlled(AsyncThrowingStream<GeminiStreamEvent, Error>)
    case events([GeminiStreamEvent])
    case fail(GeminiTransportError)
    case hangAfterFirstEvent(GeminiStreamEvent)
}

/// Thread-safe scripted `GeminiTransport` test double recording every outgoing request.
nonisolated final class ScriptedGeminiTransport: GeminiTransport {
    var pdfBriefs: [String] { state.withLock { $0.pdfBriefs } }
    var pdfModels: [String] { state.withLock { $0.pdfModels } }

    var pdfResponse: Data? {
        get { state.withLock { $0.pdfResponse } }
        set { state.withLock { $0.pdfResponse = newValue } }
    }

    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        state.withLock {
            $0.pdfBriefs.append(brief)
            $0.pdfModels.append(model)
        }
        guard let pdfResponse else { throw GeminiTransportError.decodingError("No PDF") }
        return pdfResponse
    }

    var models: [String]? {
        get { state.withLock { $0.models } }
        set { state.withLock { $0.models = newValue } }
    }

    func listModels(apiKey: String) async throws -> [String] {
        guard let models else { throw GeminiTransportError.offline("Offline") }
        return models
    }

    private struct State: Sendable {
        var pdfResponse: Data?
        var pdfBriefs: [String] = []
        var pdfModels: [String] = []
        var models: [String]?
        var turns: [ScriptedGeminiTurn]
        var recordedRequests: [GeminiStreamRequest] = []
        var didObserveCancellation = false
    }

    private let state: OSAllocatedUnfairLock<State>

    init(turns: [ScriptedGeminiTurn]) {
        self.state = OSAllocatedUnfairLock(initialState: State(turns: turns))
    }

    var recordedRequests: [GeminiStreamRequest] {
        state.withLock { $0.recordedRequests }
    }

    var didObserveCancellation: Bool {
        state.withLock { $0.didObserveCancellation }
    }

    func appendTurn(_ turn: ScriptedGeminiTurn) {
        state.withLock { $0.turns.append(turn) }
    }

    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error> {
        let nextTurn: ScriptedGeminiTurn? = state.withLock { state in
            state.recordedRequests.append(request)
            guard !state.turns.isEmpty else { return nil }
            return state.turns.removeFirst()
        }

        if case .controlled(let stream) = nextTurn { return stream }
        return AsyncThrowingStream { continuation in
            guard let turn = nextTurn else {
                continuation.finish(
                    throwing: GeminiTransportError.decodingError("No scripted Gemini turn remaining.")
                )
                return
            }

            switch turn {
            case .controlled: break
            case .events(let events):
                for event in events {
                    continuation.yield(event)
                }
                continuation.finish()

            case .fail(let error):
                continuation.finish(throwing: error)

            case .hangAfterFirstEvent(let firstEvent):
                let stateLock = self.state
                let task = Task {
                    continuation.yield(firstEvent)
                    do {
                        try await Task.sleep(for: .seconds(30))
                        continuation.yield(.completed(finishReason: "STOP"))
                        continuation.finish()
                    } catch {
                        stateLock.withLock { $0.didObserveCancellation = true }
                        continuation.finish(throwing: GeminiTransportError.cancelled)
                    }
                }
                continuation.onTermination = { _ in
                    stateLock.withLock { $0.didObserveCancellation = true }
                    task.cancel()
                }
            }
        }
    }
}

/// Deterministic `@MainActor` `PdfRendererPort` test double returning valid PDF bytes and recording
/// rendered HTML inputs.
@MainActor
final class StubA4PdfRenderer: PdfRendererPort {
    private(set) var renderedHTMLDocuments: [String] = []
    var stubPDFData: Data = Data("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".utf8)
    var errorToThrow: Error?

    func renderHTMLToA4PDF(html: String, baseURL: URL?) async throws -> Data {
        _ = baseURL
        renderedHTMLDocuments.append(html)
        if let errorToThrow {
            throw errorToThrow
        }
        return stubPDFData
    }
}
