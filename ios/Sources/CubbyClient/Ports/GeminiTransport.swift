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

/// Thin `Sendable` external HTTP/SSE transport port for the embedded Gemini MCP host (Ticket 09).
///
/// The live adapter streams Gemini SSE responses via `URLSession.bytes(for:)` with cooperative
/// task cancellation; tests substitute scripted `AsyncThrowingStream` responses without hitting the
/// network while still executing real Rust `McpServer` (`McpMode::EmbeddedMobile`) tools.
public protocol GeminiTransport: Sendable {
    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data

    func listModels(apiKey: String) async throws -> [String]

    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error>
}
