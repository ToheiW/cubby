import Foundation

public enum GeminiRole: String, Codable, Equatable, Hashable, Sendable {
    case user
    case model
    case tool
}

public struct GeminiAttachment: Codable, Equatable, Hashable, Sendable {
    public let mimeType: String
    public let data: Data

    public init(mimeType: String, data: Data) {
        self.mimeType = mimeType
        self.data = data
    }
}

public struct GeminiToolDeclaration: Equatable, Hashable, Sendable {
    public let name: String
    public let description: String
    /// Raw JSON Schema string for Gemini `functionDeclarations.parameters`.
    public let parametersJSON: String

    public init(name: String, description: String, parametersJSON: String) {
        self.name = name
        self.description = description
        self.parametersJSON = parametersJSON
    }
}

public struct GeminiFunctionCall: Codable, Equatable, Hashable, Sendable {
    public let id: String?
    public let name: String
    public let argumentsJSON: String
    public let thoughtSignature: String?

    public init(id: String? = nil, name: String, argumentsJSON: String, thoughtSignature: String? = nil) {
        self.thoughtSignature = thoughtSignature
        self.id = id
        self.name = name
        self.argumentsJSON = argumentsJSON
    }
}

public struct GeminiFunctionResponse: Codable, Equatable, Hashable, Sendable {
    public let id: String?
    public let name: String
    public let responseJSON: String

    public init(id: String? = nil, name: String, responseJSON: String) {
        self.id = id
        self.name = name
        self.responseJSON = responseJSON
    }
}

public enum GeminiMessagePart: Codable, Equatable, Hashable, Sendable {
    case text(String)
    case inlineData(GeminiAttachment)
    case functionCall(GeminiFunctionCall)
    case functionResponse(GeminiFunctionResponse)
}

public struct GeminiContentTurn: Codable, Equatable, Hashable, Sendable {
    public let role: GeminiRole
    public let parts: [GeminiMessagePart]

    public init(role: GeminiRole, parts: [GeminiMessagePart]) {
        self.role = role
        self.parts = parts
    }
}

public struct GeminiStreamRequest: Equatable, Hashable, Sendable {
    public let apiKey: String
    public let model: String
    public let systemInstruction: String
    public let contents: [GeminiContentTurn]
    public let tools: [GeminiToolDeclaration]
    public let thinkingLevel: String?

    public init(
        apiKey: String,
        model: String,
        systemInstruction: String,
        contents: [GeminiContentTurn],
        tools: [GeminiToolDeclaration],
        thinkingLevel: String? = nil
    ) {
        self.apiKey = apiKey
        self.model = model
        self.systemInstruction = systemInstruction
        self.contents = contents
        self.tools = tools
        self.thinkingLevel = thinkingLevel
    }
}

public enum GeminiStreamEvent: Equatable, Hashable, Sendable {
    case textDelta(String)
    case functionCall(GeminiFunctionCall)
    case completed(finishReason: String?)
}

public enum GeminiTransportError: Error, Equatable, Hashable, Sendable, LocalizedError {
    case offline(String)
    case unauthorized(String)
    case rateLimited(String)
    case httpStatus(Int, String)
    case decodingError(String)
    case cancelled

    public var errorDescription: String? {
        switch self {
        case .offline(let message):
            return "No internet connection: \(message)"
        case .unauthorized(let message):
            return "Gemini API authentication failed: \(message)"
        case .rateLimited(let message):
            return "Gemini API rate limit reached: \(message)"
        case .httpStatus(let code, let message):
            return "Gemini API returned HTTP \(code): \(message)"
        case .decodingError(let message):
            return "Failed to decode Gemini response stream: \(message)"
        case .cancelled:
            return "Gemini request was cancelled."
        }
    }
}

public enum GeminiBackgroundPDFPollResult: Equatable, Hashable, Sendable {
    case inProgress
    case completed(Data)
    /// The remote interaction completed without returning a PDF payload, allowing the caller
    /// to retry once with stdout fallback instructions enabled.
    case missingPDF
}

/// Thin `Sendable` external HTTP/SSE transport port for the embedded Gemini MCP host (Ticket 09).
///
/// The live adapter streams Gemini SSE responses via `URLSession.bytes(for:)` with cooperative
/// task cancellation and supports ADR-0021 background PDF interactions; tests substitute scripted
/// responses without hitting the network while still executing real Rust `McpServer`
/// (`McpMode::EmbeddedMobile`) tools.
public protocol GeminiTransport: Sendable {
    /// Whether this transport supports ADR-0021 server-side background PDF interactions
    /// (`v1beta/interactions`). Defaults to `false` so lightweight test stubs route through
    /// standard `generatePDF(...)` unless they explicitly opt in.
    var supportsBackgroundPDF: Bool { get }

    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data

    func generatePDF(
        apiKey: String,
        model: String,
        brief: String,
        thinkingLevel: String
    ) async throws -> Data

    func startBackgroundPDF(
        apiKey: String,
        model: String,
        brief: String,
        includeStdoutFallback: Bool,
        thinkingLevel: String
    ) async throws -> String

    func pollBackgroundPDF(
        apiKey: String,
        interactionId: String
    ) async throws -> GeminiBackgroundPDFPollResult

    func cancelBackgroundPDF(
        apiKey: String,
        interactionId: String
    ) async

    func listModels(apiKey: String) async throws -> [String]

    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error>
}

public extension GeminiTransport {
    var supportsBackgroundPDF: Bool { false }

    func generatePDF(
        apiKey: String,
        model: String,
        brief: String,
        thinkingLevel: String
    ) async throws -> Data {
        _ = thinkingLevel
        return try await generatePDF(apiKey: apiKey, model: model, brief: brief)
    }

    func startBackgroundPDF(
        apiKey: String,
        model: String,
        brief: String,
        includeStdoutFallback: Bool,
        thinkingLevel: String
    ) async throws -> String {
        _ = (apiKey, model, brief, includeStdoutFallback, thinkingLevel)
        throw GeminiTransportError.httpStatus(
            400,
            "Background PDF interactions are not supported by this transport."
        )
    }

    func pollBackgroundPDF(
        apiKey: String,
        interactionId: String
    ) async throws -> GeminiBackgroundPDFPollResult {
        _ = (apiKey, interactionId)
        throw GeminiTransportError.decodingError(
            "Background PDF interactions are not supported by this transport."
        )
    }

    func cancelBackgroundPDF(apiKey: String, interactionId: String) async {
        _ = (apiKey, interactionId)
    }
}
