import CubbyClient
import CubbyGemini
import Foundation
import Testing

@Suite("Gemini Transport, Schema Sanitizer, and A4 Layout")
struct GeminiTransportAndSchemaTests {
    @Test func `schema sanitizer cleans every real embedded mobile MCP tool schema`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-schema")
        defer { workspace.cleanup() }

        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)
        #expect(catalog.descriptors.count > 20)
        #expect(catalog.descriptor(for: GeminiMCPHost.renderHTMLToPDFAssetToolName) != nil)
        #expect(catalog.descriptor(for: "import_files_to_vault") == nil)
        #expect(catalog.descriptor(for: "submit_print_batch") == nil)

        for descriptor in catalog.descriptors {
            let data = try #require(descriptor.parametersJSON.data(using: .utf8))
            let obj = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
            #expect((obj["type"] as? String) == "object")
            #expect(obj["additionalProperties"] == nil)
            #expect(obj["$schema"] == nil)
        }

        // Verify property names such as `title` inside `properties` are preserved verbatim.
        let createLesson = try #require(catalog.descriptor(for: "create_lesson"))
        let createLessonObj = try #require(
            try JSONSerialization.jsonObject(with: Data(createLesson.parametersJSON.utf8))
                as? [String: Any]
        )
        let properties = try #require(createLessonObj["properties"] as? [String: Any])
        #expect(properties["title"] != nil)
        #expect(properties["aims_markdown"] != nil)
    }

    @Test func `GeminiDefaults uses gemini-4-hydrogen`() {
        #expect(GeminiDefaults.defaultModel == "gemini-4-hydrogen")
    }

    @Test func `URLSessionGeminiTransport encodes header API key, SSE query, multimodal data, and tool responses`() throws {
        let request = GeminiStreamRequest(
            apiKey: "secret-test-key",
            model: GeminiDefaults.defaultModel,
            systemInstruction: "Be helpful.",
            contents: [
                GeminiContentTurn(
                    role: .user,
                    parts: [
                        .text("Turn this worksheet into a PDF"),
                        .inlineData(GeminiAttachment(mimeType: "image/jpeg", data: Data([0xFF, 0xD8]))),
                    ]
                ),
                GeminiContentTurn(
                    role: .model,
                    parts: [
                        .functionCall(
                            GeminiFunctionCall(
                                id: "call-1",
                                name: "get_vault_overview",
                                argumentsJSON: "{}"
                            )
                        )
                    ]
                ),
                GeminiContentTurn(
                    role: .tool,
                    parts: [
                        .functionResponse(
                            GeminiFunctionResponse(
                                id: "call-1",
                                name: "get_vault_overview",
                                responseJSON: "[1, 2, 3]"
                            )
                        )
                    ]
                ),
            ],
            tools: [
                GeminiToolDeclaration(
                    name: "get_vault_overview",
                    description: "Overview",
                    parametersJSON: #"{"type":"object","additionalProperties":false}"#
                )
            ]
        )

        let urlRequest = try URLSessionGeminiTransport.makeURLRequest(for: request)
        let urlString = try #require(urlRequest.url?.absoluteString)
        #expect(urlString.contains("alt=sse"))
        #expect(!urlString.contains("secret-test-key"))
        #expect(urlRequest.value(forHTTPHeaderField: "x-goog-api-key") == "secret-test-key")

        let bodyData = try #require(urlRequest.httpBody)
        let body = try #require(try JSONSerialization.jsonObject(with: bodyData) as? [String: Any])
        let contents = try #require(body["contents"] as? [[String: Any]])
        #expect(contents.count == 3)

        // Tool response array must be wrapped inside an object for Gemini API compatibility.
        let toolTurnParts = try #require(contents[2]["parts"] as? [[String: Any]])
        let functionResponse = try #require(toolTurnParts[0]["functionResponse"] as? [String: Any])
        let wrappedResponse = try #require(functionResponse["response"] as? [String: Any])
        #expect((wrappedResponse["result"] as? [Int]) == [1, 2, 3])
    }

    @Test func `URLSessionGeminiTransport parses SSE text deltas, function calls, and error mappings`() throws {
        let chunk = """
            {
              "candidates": [
                {
                  "content": {
                    "role": "model",
                    "parts": [
                      { "text": "Checking your timetable..." },
                      {
                        "functionCall": {
                          "id": "fc-42",
                          "name": "get_timetable_week",
                          "args": { "week_date": "2026-04-20" }
                        }
                      }
                    ]
                  },
                  "finishReason": "STOP"
                }
              ]
            }
            """
        let parsed = try URLSessionGeminiTransport.parseSSEPayload(Data(chunk.utf8))
        #expect(parsed.finishReason == "STOP")
        #expect(parsed.events.count == 2)
        #expect(parsed.events[0] == .textDelta("Checking your timetable..."))

        if case .functionCall(let call) = parsed.events[1] {
            #expect(call.id == "fc-42")
            #expect(call.name == "get_timetable_week")
            #expect(call.argumentsJSON.contains("2026-04-20"))
        } else {
            Issue.record("Expected functionCall event")
        }

        #expect(URLSessionGeminiTransport.mapHTTPError(statusCode: 401, body: "invalid") == .unauthorized("invalid"))
        #expect(URLSessionGeminiTransport.mapHTTPError(statusCode: 429, body: "quota") == .rateLimited("quota"))
        if case .offline = URLSessionGeminiTransport.mapURLError(URLError(.notConnectedToInternet)) {
            // expected
        } else {
            Issue.record("Expected offline mapping for notConnectedToInternet")
        }
        #expect(URLSessionGeminiTransport.mapURLError(URLError(.cancelled)) == .cancelled)
    }

    @Test func `A4PrintLayout preserves exact ISO 216 A4 dimensions and wraps fragments`() {
        #expect(A4PrintLayout.paperRect.width == 595.28)
        #expect(A4PrintLayout.paperRect.height == 841.89)

        let printable = A4PrintLayout.printableRect()
        #expect(printable.minX == 36.0)
        #expect(printable.minY == 36.0)
        #expect(abs(printable.width - (595.28 - 72.0)) < 0.001)
        #expect(abs(printable.height - (841.89 - 72.0)) < 0.001)

        let wrapped = A4PrintLayout.prepareHTMLDocument("<h1>Raindrop Tracing</h1>")
        #expect(wrapped.contains("<!DOCTYPE html>"))
        #expect(wrapped.contains("595.28pt 841.89pt"))
        #expect(wrapped.contains("<h1>Raindrop Tracing</h1>"))

        let customPageDoc = "<html><head><style>@page { size: A4; margin: 12mm; }</style></head><body>Hi</body></html>"
        #expect(A4PrintLayout.prepareHTMLDocument(customPageDoc) == customPageDoc)
    }

    @Test func `A4PrintLayout navigation policy fails closed on nil, external, and out-of-bounds file URLs`() {
        #expect(!A4PrintLayout.shouldAllowNavigation(url: nil, allowedBaseURL: nil))
        #expect(A4PrintLayout.shouldAllowNavigation(url: URL(string: "about:blank"), allowedBaseURL: nil))
        #expect(A4PrintLayout.shouldAllowNavigation(url: URL(string: "data:text/html,<h1>Hi</h1>"), allowedBaseURL: nil))
        #expect(!A4PrintLayout.shouldAllowNavigation(url: URL(string: "https://example.com"), allowedBaseURL: nil))
        // Model HTML must NEVER be able to iframe arbitrary file:// URLs when allowedBaseURL is nil.
        #expect(!A4PrintLayout.shouldAllowNavigation(url: URL(fileURLWithPath: "/etc/passwd"), allowedBaseURL: nil))

        let base = URL(fileURLWithPath: "/tmp/cubby-base", isDirectory: true)
        #expect(
            A4PrintLayout.shouldAllowNavigation(
                url: URL(fileURLWithPath: "/tmp/cubby-base/sheet.css"),
                allowedBaseURL: base
            )
        )
        // Sibling prefix boundary attack must be rejected!
        #expect(
            !A4PrintLayout.shouldAllowNavigation(
                url: URL(fileURLWithPath: "/tmp/cubby-base-evil/vault.db"),
                allowedBaseURL: base
            )
        )
    }

    @Test func `URLSessionGeminiTransport filters Gemini 2_5 thought parts, preserves thoughtSignature, maps TLS errors non-offline, and avoids path double-encoding`() throws {
        // 1. `thought: true` parts must never leak; `thoughtSignature` on functionCall must round-trip.
        let chunk = """
            {
              "candidates": [
                {
                  "content": {
                    "role": "model",
                    "parts": [
                      { "thought": true, "text": "INTERNAL REASONING DO NOT SHOW" },
                      { "text": "Checking your schedule." },
                      {
                        "functionCall": {
                          "id": "sig-call-1",
                          "name": "get_vault_overview",
                          "args": {}
                        },
                        "thoughtSignature": "sig-token-abc123"
                      }
                    ]
                  },
                  "finishReason": "STOP"
                }
              ]
            }
            """
        let parsed = try URLSessionGeminiTransport.parseSSEPayload(Data(chunk.utf8))
        #expect(parsed.events.count == 2)
        #expect(parsed.events[0] == .textDelta("Checking your schedule."))
        guard case .functionCall(let call) = parsed.events[1] else {
            Issue.record("Expected functionCall after filtered thought part")
            return
        }

        let followUpRequest = GeminiStreamRequest(
            apiKey: "key",
            model: GeminiDefaults.defaultModel,
            systemInstruction: "",
            contents: [
                GeminiContentTurn(role: .user, parts: [.text("Hi")]),
                GeminiContentTurn(role: .model, parts: [.functionCall(call)]),
            ],
            tools: []
        )
        let encodedBody = try URLSessionGeminiTransport.encodeRequestBody(followUpRequest)
        let bodyObj = try #require(try JSONSerialization.jsonObject(with: encodedBody) as? [String: Any])
        let contents = try #require(bodyObj["contents"] as? [[String: Any]])
        let modelParts = try #require(contents[1]["parts"] as? [[String: Any]])
        #expect((modelParts[0]["thoughtSignature"] as? String) == "sig-token-abc123")

        // 2. TLS / ATS URLErrors must NOT be misclassified as `.offline`.
        let tlsMapped = URLSessionGeminiTransport.mapURLError(URLError(.serverCertificateUntrusted))
        if case .offline = tlsMapped {
            Issue.record("TLS error must not map to .offline")
        }
        let atsMapped = URLSessionGeminiTransport.mapURLError(URLError(.appTransportSecurityRequiresSecureConnection))
        if case .offline = atsMapped {
            Issue.record("ATS error must not map to .offline")
        }

        // 3. Model path validation rejects traversal and does not double-encode `%`.
        let badModelReq = GeminiStreamRequest(
            apiKey: "key",
            model: "../evil/model",
            systemInstruction: "",
            contents: [],
            tools: []
        )
        #expect(throws: GeminiTransportError.self) {
            _ = try URLSessionGeminiTransport.makeURLRequest(for: badModelReq)
        }

        let cleanReq = try URLSessionGeminiTransport.makeURLRequest(for: followUpRequest)
        #expect(cleanReq.url?.path == "/v1beta/models/gemini-4-hydrogen:streamGenerateContent")
    }
}
