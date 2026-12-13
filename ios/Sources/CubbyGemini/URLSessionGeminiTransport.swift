import CubbyClient
import Foundation
import os

/// Thread-safe bounded cache preserving Gemini `thoughtSignature` tokens on `functionCall`
/// parts across multi-turn tool loops without altering `CubbyClient`'s public port types.
private nonisolated final class ThoughtSignatureCache: Sendable {
    private struct State: Sendable {
        var signaturesByKey: [String: String] = [:]
        var insertionOrder: [String] = []
    }

    static let shared = ThoughtSignatureCache()
    private static let maxEntries = 128

    private let state = OSAllocatedUnfairLock(initialState: State())

    func store(_ signature: String, for call: GeminiFunctionCall) {
        let key = Self.cacheKey(for: call)
        state.withLock { state in
            if state.signaturesByKey[key] == nil {
                state.insertionOrder.append(key)
            }
            state.signaturesByKey[key] = signature
            while state.insertionOrder.count > Self.maxEntries {
                let oldest = state.insertionOrder.removeFirst()
                state.signaturesByKey.removeValue(forKey: oldest)
            }
        }
    }

    func signature(for call: GeminiFunctionCall) -> String? {
        let key = Self.cacheKey(for: call)
        return state.withLock { $0.signaturesByKey[key] }
    }

    private static func cacheKey(for call: GeminiFunctionCall) -> String {
        if let id = call.id, !id.isEmpty {
            return "id:\(id)|\(call.name)"
        }
        return "call:\(call.name)|\(call.argumentsJSON)"
    }
}

/// Live `GeminiTransport` adapter streaming Gemini `streamGenerateContent?alt=sse` over
/// `URLSession.bytes(for:)` with cooperative cancellation, sanitized MCP tool declarations,
/// thinking-model `thought: true` filtering + `thoughtSignature` preservation, multimodal
/// `inlineData` attachments, and accurate offline vs. security/protocol error mapping.
public nonisolated struct URLSessionGeminiTransport: GeminiTransport, Sendable {
    public static let defaultBaseURL = URL(string: "https://generativelanguage.googleapis.com")!

    public let baseURL: URL
    let session: URLSession

    public init(
        baseURL: URL = Self.defaultBaseURL,
        session: URLSession = .shared
    ) {
        self.baseURL = baseURL
        self.session = session
    }

    public func listModels(apiKey: String) async throws -> [String] {
        var token: String?
        var seenTokens = Set<String>()
        var models = Set<String>()
        repeat {
            var url = baseURL.appending(path: "v1beta/models")
            if let token {
                guard seenTokens.insert(token).inserted else {
                    throw GeminiTransportError.decodingError("Repeated model page.")
                }
                url.append(queryItems: [URLQueryItem(name: "pageToken", value: token)])
            }
            var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
            request.setValue(apiKey, forHTTPHeaderField: "x-goog-api-key")
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse else {
                throw GeminiTransportError.decodingError("Invalid model list response.")
            }
            guard (200..<300).contains(http.statusCode) else {
                throw Self.mapHTTPError(statusCode: http.statusCode, body: "")
            }
            let page = try Self.decodeModelPage(data)
            models.formUnion(page.ids)
            token = page.nextPageToken
        } while token?.isEmpty == false
        return models.sorted()
    }

    public static func decodeModelPage(_ data: Data) throws -> (ids: [String], nextPageToken: String?) {
        struct Model: Decodable {
            let name: String
            let supportedGenerationMethods: [String]?
        }
        struct Page: Decodable {
            let models: [Model]
            let nextPageToken: String?
        }
        let page = try JSONDecoder().decode(Page.self, from: data)
        // ListModels advertises generation methods but no function-calling capability.
        // Limit discovery to general-purpose families with a compatible tool interface.
        let ids = page.models.compactMap { model -> String? in
            guard model.supportedGenerationMethods?.contains("generateContent") == true,
                model.name.hasPrefix("models/gemini-") else { return nil }
            let id = String(model.name.dropFirst("models/".count))
            let pattern = #"^gemini-([0-9]+(\.[0-9]+)?-)?(hydrogen|neon|carbon|argon|pro|flash(-lite)?)(-(latest|preview|exp|[0-9]+))*$"#
            return id.range(of: pattern, options: .regularExpression) == nil ? nil : id
        }
        return (ids, page.nextPageToken)
    }

    public func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error> {
        let baseURL = self.baseURL
        let session = self.session

        return AsyncThrowingStream { continuation in
            let streamTask = Task {
                do {
                    try Task.checkCancellation()
                    let urlRequest = try Self.makeURLRequest(for: request, baseURL: baseURL)

                    CubbyLog.gemini.info(
                        "Opening Gemini SSE stream model=\(request.model, privacy: .public) turns=\(request.contents.count, privacy: .public) tools=\(request.tools.count, privacy: .public)"
                    )

                    let (bytes, response) = try await session.bytes(for: urlRequest)

                    guard let httpResponse = response as? HTTPURLResponse else {
                        throw GeminiTransportError.decodingError("Non-HTTP response from Gemini API.")
                    }

                    guard (200 ..< 300).contains(httpResponse.statusCode) else {
                        let snippet = try await Self.readErrorSnippet(from: bytes)
                        throw Self.mapHTTPError(statusCode: httpResponse.statusCode, body: snippet)
                    }

                    var lastFinishReason: String?
                    var pendingDataLines: [String] = []

                    for try await line in bytes.lines {
                        try Task.checkCancellation()

                        if line.isEmpty {
                            if !pendingDataLines.isEmpty {
                                let payload = pendingDataLines.joined(separator: "\n")
                                pendingDataLines.removeAll(keepingCapacity: true)
                                if let finish = try Self.emitSSEPayload(payload, to: continuation) {
                                    lastFinishReason = finish
                                }
                            }
                            continue
                        }

                        if line.hasPrefix(":") {
                            continue
                        }

                        if line.hasPrefix("data:") {
                            let value = String(line.dropFirst(5)).trimmingCharacters(in: .whitespaces)
                            if value == "[DONE]" {
                                continue
                            }
                            pendingDataLines.append(value)

                            let candidate = pendingDataLines.joined(separator: "\n")
                            if let data = candidate.data(using: .utf8),
                                (try? JSONSerialization.jsonObject(with: data)) != nil
                            {
                                pendingDataLines.removeAll(keepingCapacity: true)
                                if let finish = try Self.emitSSEPayload(candidate, to: continuation) {
                                    lastFinishReason = finish
                                }
                            }
                        }
                    }

                    if !pendingDataLines.isEmpty {
                        let payload = pendingDataLines.joined(separator: "\n")
                        if let finish = try Self.emitSSEPayload(payload, to: continuation) {
                            lastFinishReason = finish
                        }
                    }

                    try Task.checkCancellation()
                    continuation.yield(.completed(finishReason: lastFinishReason))
                    continuation.finish()
                } catch is CancellationError {
                    continuation.finish(throwing: GeminiTransportError.cancelled)
                } catch let transportError as GeminiTransportError {
                    continuation.finish(throwing: transportError)
                } catch let urlError as URLError {
                    continuation.finish(throwing: Self.mapURLError(urlError))
                } catch {
                    CubbyLog.gemini.error(
                        "Gemini stream failed: \(error.localizedDescription, privacy: .public)"
                    )
                    continuation.finish(
                        throwing: GeminiTransportError.decodingError(error.localizedDescription)
                    )
                }
            }

            continuation.onTermination = { _ in
                streamTask.cancel()
            }
        }
    }

    // MARK: - Request & SSE Encoding/Decoding (Exposed for Deterministic Testing)

    public static func makeURLRequest(
        for request: GeminiStreamRequest,
        baseURL: URL = Self.defaultBaseURL
    ) throws -> URLRequest {
        var result = try modelRequest(model: request.model, apiKey: request.apiKey, baseURL: baseURL, streaming: true)
        result.httpBody = try encodeRequestBody(request)
        return result
    }

    static func modelRequest(model: String, apiKey: String, baseURL: URL, streaming: Bool) throws -> URLRequest {
        let rawModel = model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rawModel.isEmpty,
            !rawModel.contains("/"),
            !rawModel.contains(".."),
            !rawModel.contains("?"),
            !rawModel.contains("#")
        else {
            throw GeminiTransportError.decodingError("Invalid Gemini model identifier.")
        }

        // Assign raw path segment to URLComponents.path so URLComponents percent-encodes once
        // without double-encoding `%` sequences.
        var components = URLComponents(url: baseURL, resolvingAgainstBaseURL: false)
        let method = streaming ? "streamGenerateContent" : "generateContent"
        components?.path = "/v1beta/models/\(rawModel):\(method)"
        components?.queryItems = streaming ? [URLQueryItem(name: "alt", value: "sse")] : nil

        guard let url = components?.url else {
            throw GeminiTransportError.decodingError("Failed to construct Gemini endpoint URL.")
        }

        var urlRequest = URLRequest(url: url)
        urlRequest.httpMethod = "POST"
        urlRequest.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
        urlRequest.setValue(streaming ? "text/event-stream" : "application/json", forHTTPHeaderField: "Accept")
        urlRequest.setValue(apiKey, forHTTPHeaderField: "x-goog-api-key")
        return urlRequest
    }

    public static func encodeRequestBody(_ request: GeminiStreamRequest) throws -> Data {
        var payload: [String: Any] = [:]

        let trimmedSystem = request.systemInstruction.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedSystem.isEmpty {
            payload["systemInstruction"] = [
                "parts": [
                    ["text": trimmedSystem]
                ]
            ]
        }

        var encodedContents: [[String: Any]] = []
        for turn in request.contents {
            let apiRole: String = switch turn.role {
            case .user, .tool:
                "user"
            case .model:
                "model"
            }

            var encodedParts: [[String: Any]] = []
            for part in turn.parts {
                switch part {
                case .text(let text):
                    encodedParts.append(["text": text])
                case .inlineData(let attachment):
                    encodedParts.append([
                        "inlineData": [
                            "mimeType": attachment.mimeType,
                            "data": attachment.data.base64EncodedString(),
                        ]
                    ])
                case .functionCall(let call):
                    let argsObject = parseJSONObject(call.argumentsJSON) ?? [:]
                    var callDict: [String: Any] = [
                        "name": call.name,
                        "args": argsObject,
                    ]
                    if let id = call.id, !id.isEmpty {
                        callDict["id"] = id
                    }
                    var partDict: [String: Any] = ["functionCall": callDict]
                    if let signature = ThoughtSignatureCache.shared.signature(for: call) {
                        partDict["thoughtSignature"] = signature
                    }
                    encodedParts.append(partDict)
                case .functionResponse(let response):
                    let responseObject = parseOrWrapJSONObject(response.responseJSON)
                    var responseDict: [String: Any] = [
                        "name": response.name,
                        "response": responseObject,
                    ]
                    if let id = response.id, !id.isEmpty {
                        responseDict["id"] = id
                    }
                    encodedParts.append(["functionResponse": responseDict])
                }
            }

            if !encodedParts.isEmpty {
                encodedContents.append([
                    "role": apiRole,
                    "parts": encodedParts,
                ])
            }
        }
        payload["contents"] = encodedContents

        if !request.tools.isEmpty {
            var declarations: [[String: Any]] = []
            declarations.reserveCapacity(request.tools.count)
            for tool in request.tools {
                var declaration: [String: Any] = [
                    "name": tool.name,
                    "description": tool.description,
                ]
                if let sanitizedParameters = GeminiSchemaSanitizer.sanitizeSchemaJSONString(
                    tool.parametersJSON
                ) {
                    declaration["parameters"] = sanitizedParameters
                }
                declarations.append(declaration)
            }
            payload["tools"] = [
                ["functionDeclarations": declarations]
            ]
        }

        do {
            return try JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys])
        } catch {
            throw GeminiTransportError.decodingError(
                "Failed to serialize Gemini request body: \(error.localizedDescription)"
            )
        }
    }

    public static func parseSSEPayload(
        _ jsonData: Data
    ) throws -> (events: [GeminiStreamEvent], finishReason: String?) {
        let rawObject: Any
        do {
            rawObject = try JSONSerialization.jsonObject(with: jsonData)
        } catch {
            throw GeminiTransportError.decodingError(
                "Malformed Gemini SSE JSON chunk: \(error.localizedDescription)"
            )
        }

        guard let root = rawObject as? [String: Any] else {
            throw GeminiTransportError.decodingError("Gemini SSE chunk was not a JSON object.")
        }

        if let errorObj = root["error"] as? [String: Any] {
            let code = (errorObj["code"] as? Int) ?? 500
            let message = (errorObj["message"] as? String) ?? "Gemini API error"
            throw mapHTTPError(statusCode: code, body: message)
        }

        guard let candidates = root["candidates"] as? [[String: Any]],
            let firstCandidate = candidates.first
        else {
            return ([], nil)
        }

        let finishReason = firstCandidate["finishReason"] as? String
        var events: [GeminiStreamEvent] = []

        if let content = firstCandidate["content"] as? [String: Any],
            let parts = content["parts"] as? [[String: Any]]
        {
            for part in parts {
                // Gemini thinking models emit internal reasoning parts with `thought: true`;
                // filter them so internal chain-of-thought never leaks into visible replies.
                if (part["thought"] as? Bool) == true {
                    continue
                }

                if let text = part["text"] as? String, !text.isEmpty {
                    events.append(.textDelta(text))
                }
                if let functionCall = part["functionCall"] as? [String: Any],
                    let name = functionCall["name"] as? String
                {
                    let callId = functionCall["id"] as? String
                    let argsObject = functionCall["args"] ?? [String: Any]()
                    let argsJSON = serializeJSON(argsObject) ?? "{}"
                    let call = GeminiFunctionCall(id: callId, name: name, argumentsJSON: argsJSON)
                    if let thoughtSignature = part["thoughtSignature"] as? String,
                        !thoughtSignature.isEmpty
                    {
                        ThoughtSignatureCache.shared.store(thoughtSignature, for: call)
                    }
                    events.append(.functionCall(call))
                }
            }
        }

        return (events, finishReason)
    }

    public static func mapURLError(_ error: URLError) -> GeminiTransportError {
        switch error.code {
        case .cancelled:
            return .cancelled
        case .notConnectedToInternet,
            .networkConnectionLost,
            .timedOut,
            .cannotFindHost,
            .cannotConnectToHost,
            .dnsLookupFailed,
            .dataNotAllowed,
            .internationalRoamingOff,
            .callIsActive:
            return .offline(error.localizedDescription)
        default:
            // Preserve non-connectivity URLErrors (e.g., TLS/ATS/protocol failures) as non-offline
            // transport failures instead of mislabeling them as offline.
            return .httpStatus(
                0,
                "Network request failed (\(error.code.rawValue)): \(error.localizedDescription)"
            )
        }
    }

    public static func mapHTTPError(statusCode: Int, body: String) -> GeminiTransportError {
        let trimmed = body.trimmingCharacters(in: .whitespacesAndNewlines)
        let message =
            extractAPIErrorMessage(from: trimmed) ?? (trimmed.isEmpty ? "HTTP \(statusCode)" : trimmed)

        switch statusCode {
        case 401, 403:
            return .unauthorized(message)
        case 429:
            return .rateLimited(message)
        default:
            return .httpStatus(statusCode, message)
        }
    }

    // MARK: - Helpers

    private static func emitSSEPayload(
        _ payload: String,
        to continuation: AsyncThrowingStream<GeminiStreamEvent, Error>.Continuation
    ) throws -> String? {
        let trimmed = payload.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed != "[DONE]" else {
            return nil
        }
        guard let data = trimmed.data(using: .utf8) else {
            throw GeminiTransportError.decodingError("Invalid UTF-8 in Gemini SSE payload.")
        }
        let parsed = try parseSSEPayload(data)
        for event in parsed.events {
            continuation.yield(event)
        }
        return parsed.finishReason
    }

    private static func readErrorSnippet(from bytes: URLSession.AsyncBytes) async throws -> String {
        var buffer: [UInt8] = []
        buffer.reserveCapacity(1024)
        for try await byte in bytes {
            buffer.append(byte)
            if buffer.count >= 4096 {
                break
            }
        }
        return String(decoding: buffer, as: UTF8.self)
    }

    private static func extractAPIErrorMessage(from body: String) -> String? {
        guard let data = body.data(using: .utf8),
            let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else {
            return nil
        }
        if let errorDict = root["error"] as? [String: Any],
            let message = errorDict["message"] as? String
        {
            return message
        }
        return nil
    }

    private static func parseJSONObject(_ raw: String) -> [String: Any]? {
        guard let data = raw.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    private static func parseOrWrapJSONObject(_ raw: String) -> [String: Any] {
        guard let data = raw.data(using: .utf8),
            let parsed = try? JSONSerialization.jsonObject(with: data)
        else {
            return ["result": raw]
        }
        if let dict = parsed as? [String: Any] {
            return dict
        }
        return ["result": parsed]
    }

    private static func serializeJSON(_ object: Any) -> String? {
        guard JSONSerialization.isValidJSONObject(object),
            let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
        else {
            return nil
        }
        return String(decoding: data, as: UTF8.self)
    }
}
