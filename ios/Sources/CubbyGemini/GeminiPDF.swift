import CoreGraphics
import CubbyClient
import Foundation

// A separate generation keeps executable code and binary output out of chat history.
// Only Google's sandbox runs the code. Never evaluate model text on the device.
extension URLSessionGeminiTransport {
    static let pdfInstructions = """
                Use Python code execution and ReportLab with pageCompression=1 to create one finished A4 PDF.
                Draw in points on 595.28 x 841.89 pages in a single code-execution pass. Measure text, wrap it,
                and verify bounds mathematically in Python—do not render pages to images or run visual inspection loops.
                Respect requested page count. Save worksheet.pdf and return it as application/pdf.
                Do not print base64 or PDF bytes to stdout. Keep your final reply to one short sentence. Do not use HTML.
                """

    static let pdfInstructionsWithStdoutFallback = """
                Use Python code execution and ReportLab with pageCompression=1 to create one finished A4 PDF.
                Draw in points on 595.28 x 841.89 pages in a single code-execution pass. Measure text, wrap it,
                and verify bounds mathematically in Python—do not render pages to images or run visual inspection loops.
                Respect requested page count. Save worksheet.pdf and return it as application/pdf.
                Also print one line prefixed CUBBY_PDF_GZ: followed by base64 of raw-deflated worksheet.pdf bytes
                (zlib.compress(data, 9)[2:-4]). Never transcribe base64 into your chat reply. Do not use HTML.
                """

    static let pdfMissingError = "Gemini did not return a PDF. Nothing was saved."
    static let interactionPDFMissingError = "Gemini finished without a PDF."

    static func supportsThinkingLevel(_ model: String) -> Bool {
        model.hasPrefix("gemini-4-") || model.hasPrefix("gemini-3.8-") || model.hasPrefix("gemini-3-")
    }

    public var supportsBackgroundPDF: Bool { true }

    public func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        try await generatePDF(apiKey: apiKey, model: model, brief: brief, thinkingLevel: "low")
    }

    public func generatePDF(
        apiKey: String,
        model: String,
        brief: String,
        thinkingLevel: String
    ) async throws -> Data {
        do {
            return try await generatePDF(
                apiKey: apiKey, model: model, brief: brief,
                includeStdoutFallback: false, thinkingLevel: thinkingLevel
            )
        } catch GeminiTransportError.decodingError(Self.pdfMissingError) {
            return try await generatePDF(
                apiKey: apiKey, model: model, brief: brief,
                includeStdoutFallback: true, thinkingLevel: thinkingLevel
            )
        }
    }

    func generatePDF(
        apiKey: String,
        model: String,
        brief: String,
        includeStdoutFallback: Bool,
        thinkingLevel: String = "low"
    ) async throws -> Data {
        var request = try Self.modelRequest(model: model, apiKey: apiKey, baseURL: baseURL, streaming: false)
        let instructions = includeStdoutFallback ? Self.pdfInstructionsWithStdoutFallback : Self.pdfInstructions
        var body: [String: Any] = [
            "tools": [["codeExecution": [String: String]()]],
            "systemInstruction": ["parts": [["text": instructions]]],
            "contents": [["role": "user", "parts": [["text": brief]]]],
        ]
        if Self.supportsThinkingLevel(model) {
            body["generationConfig"] = ["thinkingConfig": ["thinkingLevel": thinkingLevel.uppercased()]]
        }
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let response = try await checkedResponse(request)
        switch try Self.pdfOutput(response) {
        case .bytes(let data):
            return data
        case .file(let id):
            // Build the download URL from a validated ID, never send credentials to a supplied URL.
            let url = baseURL.appending(path: "download/v1beta/files/\(id):download")
                .appending(queryItems: [URLQueryItem(name: "alt", value: "media")])
            var download = URLRequest(url: url)
            download.setValue(apiKey, forHTTPHeaderField: "x-goog-api-key")
            return try await checkedResponse(download)
        }
    }

    private func checkedResponse(_ original: URLRequest) async throws -> Data {
        // Unlike streaming chat, Gemini may send no bytes until the whole worksheet is ready.
        var request = original
        request.timeoutInterval = 600
        let (data, response) = try await session.data(for: request)
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else {
            throw GeminiTransportError.decodingError("Missing PDF response.")
        }
        guard (200 ..< 300).contains(http.statusCode) else {
            throw GeminiRetry.httpError(http, body: String(decoding: data.prefix(4096), as: UTF8.self))
        }
        return data
    }

    enum PDFOutput: Equatable {
        case bytes(Data)
        case file(String)
    }

    static func pdfOutput(_ response: Data) throws -> PDFOutput {
        let root = try JSONSerialization.jsonObject(with: response) as? [String: Any]
        let candidate = (root?["candidates"] as? [[String: Any]])?.first
        let content = candidate?["content"] as? [String: Any]
        let parts = content?["parts"] as? [[String: Any]] ?? []
        var fallback: PDFOutput?
        for part in parts where part["thought"] as? Bool != true {
            if let blob = part["inlineData"] as? [String: Any],
                blob["mimeType"] as? String == "application/pdf",
                let encoded = blob["data"] as? String, let bytes = Data(base64Encoded: encoded)
            {
                return .bytes(bytes)
            }
            if let file = part["fileData"] as? [String: Any],
                file["mimeType"] as? String == "application/pdf",
                let uri = file["fileUri"] as? String,
                let match = uri.wholeMatch(of: #/https://generativelanguage\.googleapis\.com/(?:download/)?v1beta/files/([a-zA-Z0-9_-]+)(?::download(?:\?alt=media)?)?/#)
            {
                return .file(String(match.1))
            }
            // Some models only expose stdout from the code execution sandbox.
            if let result = part["codeExecutionResult"] as? [String: Any],
                result["outcome"] as? String == "OUTCOME_OK",
                let output = result["output"] as? String,
                let bytes = Self.decodeStdoutPDF(output)
            {
                fallback = .bytes(bytes)
            }
        }
        guard let fallback else {
            throw GeminiTransportError.decodingError(Self.pdfMissingError)
        }
        return fallback
    }

    static func decodeStdoutPDF(_ output: String) -> Data? {
        for line in output.split(whereSeparator: \.isNewline).reversed() {
            if line.hasPrefix("CUBBY_PDF_GZ:"),
                let compressed = Data(base64Encoded: String(line.dropFirst("CUBBY_PDF_GZ:".count))),
                let inflated = try? (compressed as NSData).decompressed(using: .zlib) as Data
            {
                return inflated
            }
            if line.hasPrefix("CUBBY_PDF:"),
                let bytes = Data(base64Encoded: String(line.dropFirst("CUBBY_PDF:".count)))
            {
                return bytes
            }
        }
        return nil
    }
}

nonisolated enum GeminiPDF {
    @concurrent static func validate(_ data: Data) async throws {
        guard data.starts(with: "%PDF-".utf8),
            let provider = CGDataProvider(data: data as CFData),
            let document = CGPDFDocument(provider), !document.isEncrypted,
            document.numberOfPages > 0
        else { throw GeminiTransportError.decodingError("Gemini returned an unreadable PDF.") }

        for index in 1...document.numberOfPages {
            try Task.checkCancellation()
            guard let page = document.page(at: index) else {
                throw GeminiTransportError.decodingError("Missing PDF page.")
            }
            let box = page.getBoxRect(.mediaBox)
            guard abs(min(box.width, box.height) - A4PaperMetrics.widthPoints) < 1,
                abs(max(box.width, box.height) - A4PaperMetrics.heightPoints) < 1
            else { throw GeminiTransportError.decodingError("Gemini returned a non-A4 page.") }
        }
    }
}

extension URLSessionGeminiTransport {
    // Only the reviewed, standalone PDF brief crosses this boundary. No chat or MCP context.
    public func startBackgroundPDF(
        apiKey: String,
        model: String,
        brief: String,
        includeStdoutFallback: Bool = false,
        thinkingLevel: String = "low"
    ) async throws -> String {
        var request = interactionRequest(apiKey: apiKey)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let instructions = includeStdoutFallback ? Self.pdfInstructionsWithStdoutFallback : Self.pdfInstructions
        request.httpBody = try JSONSerialization.data(withJSONObject: [
            "model": model, "input": brief, "background": true, "store": true,
            "system_instruction": instructions,
            "tools": [["type": "code_execution"]],
            "generation_config": ["thinking_level": thinkingLevel.lowercased()],
        ])
        let data = try await checkedResponse(request)
        guard let root = try JSONSerialization.jsonObject(with: data) as? [String: Any],
            let id = root["id"] as? String, Self.validInteractionID(id)
        else { throw GeminiTransportError.decodingError("Missing PDF job identifier.") }
        return id
    }

    static func validInteractionID(_ id: String) -> Bool {
        id.wholeMatch(of: #/[a-zA-Z0-9_=-]+/#) != nil
    }

    private func interactionRequest(apiKey: String) -> URLRequest {
        var request = URLRequest(url: baseURL.appending(path: "v1beta/interactions"))
        request.setValue(apiKey, forHTTPHeaderField: "x-goog-api-key")
        request.setValue("2026-05-20", forHTTPHeaderField: "Api-Revision")
        return request
    }

    public func cancelBackgroundPDF(apiKey: String, interactionId: String) async {
        guard Self.validInteractionID(interactionId) else { return }
        var request = interactionRequest(apiKey: apiKey)
        request.httpMethod = "POST"
        request.url?.append(path: interactionId + "/cancel")
        _ = try? await session.data(for: request)
    }

    public func pollBackgroundPDF(
        apiKey: String,
        interactionId: String
    ) async throws -> GeminiBackgroundPDFPollResult {
        guard Self.validInteractionID(interactionId) else {
            throw GeminiTransportError.decodingError("Invalid PDF job.")
        }
        var request = interactionRequest(apiKey: apiKey)
        request.url?.append(path: interactionId)
        return try Self.interactionPDFResult(await checkedResponse(request))
    }

    static func interactionPDFResult(_ data: Data) throws -> GeminiBackgroundPDFPollResult {
        let root = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        switch root?["status"] as? String {
        case "in_progress", "queued":
            return .inProgress
        case "completed":
            let steps = root?["steps"] as? [[String: Any]] ?? []
            for step in steps.reversed() where step["type"] as? String == "code_execution_result" {
                let result = step["result"]
                let items = result as? [[String: Any]] ?? []
                for item in items where item["mime_type"] as? String == "application/pdf" {
                    if let encoded = item["data"] as? String, let bytes = Data(base64Encoded: encoded) {
                        return .completed(bytes)
                    }
                }
                for output in [result as? String].compactMap({ $0 }) + items.compactMap({ $0["text"] as? String }) {
                    if let bytes = Self.decodeStdoutPDF(output) {
                        return .completed(bytes)
                    }
                }
            }
            return .missingPDF
        default:
            throw GeminiTransportError.decodingError("The background PDF job failed or expired.")
        }
    }
}
