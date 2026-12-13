import CoreGraphics
import CubbyClient
import Foundation

// A separate generation keeps executable code and binary output out of chat history.
// Only Google's sandbox runs the code. Never evaluate model text on the device.
extension URLSessionGeminiTransport {
    public func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        var request = try Self.modelRequest(model: model, apiKey: apiKey, baseURL: baseURL, streaming: false)
        request.httpBody = try JSONSerialization.data(withJSONObject: [
            "tools": [["codeExecution": [String: String]()]],
            "systemInstruction": ["parts": [["text": """
                Use Python code execution and ReportLab to create one finished A4 PDF.
                Draw in points on 595.28 x 841.89 pages. Measure text, wrap it, and check all
                elements fit inside their containers and page margins. Respect requested page count.
                Save worksheet.pdf and return it as application/pdf. Also print the complete PDF
                bytes as one base64 line prefixed CUBBY_PDF: from Python, for clients without
                file output. Never transcribe base64 into your chat reply. Do not use HTML.
                """]]],
            "contents": [["role": "user", "parts": [["text": brief]]]],
        ])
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
        request.timeoutInterval = 300
        let (data, response) = try await session.data(for: request)
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else {
            throw GeminiTransportError.decodingError("Missing PDF response.")
        }
        guard (200 ..< 300).contains(http.statusCode) else {
            throw Self.mapHTTPError(statusCode: http.statusCode, body: String(decoding: data.prefix(4096), as: UTF8.self))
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
                let line = output.split(whereSeparator: \.isNewline).last(where: { $0.hasPrefix("CUBBY_PDF:") }),
                let bytes = Data(base64Encoded: String(line.dropFirst("CUBBY_PDF:".count)))
            {
                fallback = .bytes(bytes)
            }
        }
        guard let fallback else {
            throw GeminiTransportError.decodingError("Gemini did not return a PDF. Nothing was saved.")
        }
        return fallback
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
