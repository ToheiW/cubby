import CoreGraphics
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

/// Generates a minimal valid A4 PDF byte payload (`595.28 × 841.89` pt) for deterministic tests.
nonisolated func makeTestA4PDF(width: CGFloat = 595.28, marker: String? = nil) -> Data {
    let data = NSMutableData()
    var box = CGRect(x: 0, y: 0, width: width, height: 841.89)
    guard let consumer = CGDataConsumer(data: data),
        let context = CGContext(consumer: consumer, mediaBox: &box, nil)
    else {
        return Data()
    }
    context.beginPDFPage(nil)
    context.strokeEllipse(in: CGRect(x: 40, y: 40, width: 30, height: 30))
    context.endPDFPage()
    context.closePDF()
    var result = data as Data
    if let marker {
        result.append(Data("\n% \(marker)\n".utf8))
    }
    return result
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

/// Scripted action for `GeminiTransport.startBackgroundPDF`.
nonisolated enum ScriptedBackgroundPDFStart: Sendable {
    case interactionId(String)
    case fail(GeminiTransportError)
}

/// Scripted action for `GeminiTransport.pollBackgroundPDF`.
nonisolated enum ScriptedBackgroundPDFPoll: Sendable {
    case result(GeminiBackgroundPDFPollResult)
    case fail(GeminiTransportError)
    case hang
}

/// Scripted action for `GeminiTransport.generatePDF`.
nonisolated enum ScriptedStandardPDFResult: Sendable {
    case data(Data)
    case fail(GeminiTransportError)
}

nonisolated struct RecordedBackgroundPDFStart: Equatable, Sendable {
    let model: String
    let brief: String
    let includeStdoutFallback: Bool
    let thinkingLevel: String
}

/// Thread-safe scripted `GeminiTransport` test double recording every outgoing request,
/// including ADR-0021 background PDF start/poll/cancel interactions.
nonisolated final class ScriptedGeminiTransport: GeminiTransport {
    let supportsBackgroundPDF: Bool

    var pdfBriefs: [String] { state.withLock { $0.pdfBriefs } }
    var pdfModels: [String] { state.withLock { $0.pdfModels } }
    var pdfThinkingLevels: [String] { state.withLock { $0.pdfThinkingLevels } }
    var startedBackgroundPDFs: [RecordedBackgroundPDFStart] { state.withLock { $0.startedBackgroundPDFs } }
    var polledInteractionIds: [String] { state.withLock { $0.polledInteractionIds } }
    var cancelledInteractionIds: [String] { state.withLock { $0.cancelledInteractionIds } }

    var pdfResponse: Data? {
        get { state.withLock { $0.pdfResponse } }
        set { state.withLock { $0.pdfResponse = newValue } }
    }

    var models: [String]? {
        get { state.withLock { $0.models } }
        set { state.withLock { $0.models = newValue } }
    }

    private struct State: Sendable {
        var pdfResponse: Data?
        var standardPDFQueue: [ScriptedStandardPDFResult] = []
        var pdfBriefs: [String] = []
        var pdfModels: [String] = []
        var pdfThinkingLevels: [String] = []
        var backgroundStartQueue: [ScriptedBackgroundPDFStart] = []
        var backgroundPollQueue: [ScriptedBackgroundPDFPoll] = []
        var startedBackgroundPDFs: [RecordedBackgroundPDFStart] = []
        var polledInteractionIds: [String] = []
        var cancelledInteractionIds: [String] = []
        var models: [String]?
        var turns: [ScriptedGeminiTurn]
        var recordedRequests: [GeminiStreamRequest] = []
        var didObserveCancellation = false
    }

    private let state: OSAllocatedUnfairLock<State>

    init(
        turns: [ScriptedGeminiTurn],
        supportsBackgroundPDF: Bool = false,
        backgroundStarts: [ScriptedBackgroundPDFStart] = [],
        backgroundPolls: [ScriptedBackgroundPDFPoll] = [],
        standardPDFResults: [ScriptedStandardPDFResult] = []
    ) {
        self.supportsBackgroundPDF = supportsBackgroundPDF
        self.state = OSAllocatedUnfairLock(
            initialState: State(
                standardPDFQueue: standardPDFResults,
                backgroundStartQueue: backgroundStarts,
                backgroundPollQueue: backgroundPolls,
                turns: turns
            )
        )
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

    func appendBackgroundStart(_ action: ScriptedBackgroundPDFStart) {
        state.withLock { $0.backgroundStartQueue.append(action) }
    }

    func appendBackgroundPoll(_ action: ScriptedBackgroundPDFPoll) {
        state.withLock { $0.backgroundPollQueue.append(action) }
    }

    func appendStandardPDFResult(_ action: ScriptedStandardPDFResult) {
        state.withLock { $0.standardPDFQueue.append(action) }
    }

    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        try await generatePDF(apiKey: apiKey, model: model, brief: brief, thinkingLevel: "low")
    }

    func generatePDF(
        apiKey: String,
        model: String,
        brief: String,
        thinkingLevel: String
    ) async throws -> Data {
        _ = apiKey
        let scripted: ScriptedStandardPDFResult? = state.withLock { state in
            state.pdfBriefs.append(brief)
            state.pdfModels.append(model)
            state.pdfThinkingLevels.append(thinkingLevel)
            if !state.standardPDFQueue.isEmpty {
                return state.standardPDFQueue.removeFirst()
            }
            return state.pdfResponse.map(ScriptedStandardPDFResult.data)
        }
        guard let scripted else {
            throw GeminiTransportError.decodingError("No PDF")
        }
        switch scripted {
        case .data(let data):
            return data
        case .fail(let error):
            throw error
        }
    }

    func startBackgroundPDF(
        apiKey: String,
        model: String,
        brief: String,
        includeStdoutFallback: Bool,
        thinkingLevel: String
    ) async throws -> String {
        _ = apiKey
        let next: ScriptedBackgroundPDFStart? = state.withLock { state in
            state.startedBackgroundPDFs.append(
                RecordedBackgroundPDFStart(
                    model: model,
                    brief: brief,
                    includeStdoutFallback: includeStdoutFallback,
                    thinkingLevel: thinkingLevel
                )
            )
            guard !state.backgroundStartQueue.isEmpty else { return nil }
            return state.backgroundStartQueue.removeFirst()
        }
        guard let next else {
            throw GeminiTransportError.decodingError("No scripted background PDF start remaining.")
        }
        switch next {
        case .interactionId(let id):
            return id
        case .fail(let error):
            throw error
        }
    }

    func pollBackgroundPDF(
        apiKey: String,
        interactionId: String
    ) async throws -> GeminiBackgroundPDFPollResult {
        _ = apiKey
        let next: ScriptedBackgroundPDFPoll? = state.withLock { state in
            state.polledInteractionIds.append(interactionId)
            guard !state.backgroundPollQueue.isEmpty else { return nil }
            return state.backgroundPollQueue.removeFirst()
        }
        guard let next else {
            throw GeminiTransportError.decodingError("No scripted background PDF poll remaining.")
        }
        switch next {
        case .result(let result):
            return result
        case .fail(let error):
            throw error
        case .hang:
            do {
                try await Task.sleep(for: .seconds(30))
                return .inProgress
            } catch {
                state.withLock { $0.didObserveCancellation = true }
                throw CancellationError()
            }
        }
    }

    func cancelBackgroundPDF(apiKey: String, interactionId: String) async {
        _ = apiKey
        state.withLock { $0.cancelledInteractionIds.append(interactionId) }
    }

    func listModels(apiKey: String) async throws -> [String] {
        _ = apiKey
        guard let models else { throw GeminiTransportError.offline("Offline") }
        return models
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
