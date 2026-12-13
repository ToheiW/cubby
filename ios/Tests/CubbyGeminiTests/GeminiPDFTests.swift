import CoreGraphics
import CubbyClient
@testable import CubbyGemini
import Foundation
import Testing

struct GeminiPDFTests {
    private func worksheet(width: CGFloat = 595.28) throws -> Data {
        let data = NSMutableData()
        var box = CGRect(x: 0, y: 0, width: width, height: 841.89)
        let consumer = try #require(CGDataConsumer(data: data))
        let context = try #require(CGContext(consumer: consumer, mediaBox: &box, nil))
        context.beginPDFPage(nil)
        context.strokeEllipse(in: CGRect(x: 40, y: 40, width: 30, height: 30))
        context.endPDFPage()
        context.closePDF()
        return data as Data
    }

    @Test func directPDFPersistsOriginalBytesAndRejectsBadResponses() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-direct-pdf")
        defer { workspace.cleanup() }
        let renderer = StubA4PdfRenderer()
        let bytes = try worksheet()
        let responses: [Data?] = [nil, Data("%PDF-invalid".utf8), try worksheet(width: 612), bytes]
        let transport = ScriptedGeminiTransport(turns: [])
        let store = GeminiStore(
            client: workspace.client, transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: renderer, chatDatabase: workspace.chatDatabase
        )
        await store.load()
        for (index, response) in responses.enumerated() {
            transport.pdfResponse = response
            let call = GeminiFunctionCall(
                id: "worksheet-\(index)", name: "generate_pdf_asset",
                argumentsJSON: #"{"title":"Cookies","brief":"Draw a cookie","filename":"cookies.pdf"}"#
            )
            transport.appendTurn(.events([.functionCall(call), .completed(finishReason: "STOP")]))
            transport.appendTurn(.events([.textDelta("Finished"), .completed(finishReason: "STOP")]))
            store.draftText = "Make worksheet \(index)"
            await store.sendDraft()
            let reply = try #require(store.messages.last)
            let assets = try await workspace.client.library().assets
            #expect(renderer.renderedHTMLDocuments.isEmpty)
            #expect(reply.toolActivities.last?.succeeded == (response == bytes))
            if response == bytes {
                let asset = try #require(assets.first)
                let path = try #require(asset.localFilePath)
                #expect(try Data(contentsOf: URL(fileURLWithPath: path)) == bytes)
                #expect(reply.resultCards.first?.destination == .openAssetQuickLook(assetId: asset.id))
            } else {
                #expect(assets.isEmpty)
                #expect(reply.resultCards.isEmpty)
            }
        }
        let request = try #require(transport.recordedRequests.first)
        #expect(request.tools.contains { $0.name == "generate_pdf_asset" && $0.parametersJSON.contains("brief") })
    }

    @Test func acceptsOnlyPDFPartsOrSuccessfulSandboxOutput() throws {
        func parse(_ part: String) throws -> URLSessionGeminiTransport.PDFOutput {
            let json = #"{"candidates":[{"content":{"parts":[\#(part)]}}]}"#
            return try URLSessionGeminiTransport.pdfOutput(Data(json.utf8))
        }
        let payload = Data("abc".utf8)
        #expect(try parse(#"{"inlineData":{"mimeType":"application/pdf","data":"YWJj"}}"#) == .bytes(payload))
        #expect(try parse(#"{"codeExecutionResult":{"outcome":"OUTCOME_OK","output":"CUBBY_PDF:YWJj"}}"#) == .bytes(payload))
        #expect(try parse(#"{"fileData":{"mimeType":"application/pdf","fileUri":"https://generativelanguage.googleapis.com/v1beta/files/abc"}}"#) == .file("abc"))
        for part in [
            #"{"text":"CUBBY_PDF:YWJj"}"#,
            #"{"thought":true,"inlineData":{"mimeType":"application/pdf","data":"YWJj"}}"#,
            #"{"codeExecutionResult":{"outcome":"OUTCOME_FAILED","output":"CUBBY_PDF:YWJj"}}"#,
            #"{"fileData":{"mimeType":"application/pdf","fileUri":"https://example.com/v1beta/files/abc"}}"#,
        ] {
            #expect(throws: GeminiTransportError.self) { try parse(part) }
        }
    }
}

private nonisolated final class PDFProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url, request.value(forHTTPHeaderField: "x-goog-api-key") == "test" else {
            client?.urlProtocol(self, didFailWithError: URLError(.userAuthenticationRequired))
            return
        }
        #expect(request.timeoutInterval == 300, "PDF request \(request.httpMethod ?? "") needs time for Gemini code execution and delivery")
        let data: Data
        switch (request.httpMethod, url.absoluteString) {
        case ("POST", "https://generativelanguage.googleapis.com/v1beta/models/test-model:generateContent"):
            var body = request.httpBody ?? Data()
            if let stream = request.httpBodyStream {
                stream.open()
                defer { stream.close() }
                var buffer = [UInt8](repeating: 0, count: 4096)
                while stream.hasBytesAvailable {
                    let count = stream.read(&buffer, maxLength: 4096)
                    if count <= 0 { break }
                    body.append(contentsOf: buffer.prefix(count))
                }
            }
            let json = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any]
            let tools = json?["tools"] as? [[String: Any]]
            guard tools?.count == 1, tools?.first?["codeExecution"] != nil,
                String(decoding: body, as: UTF8.self).contains("Cookie worksheet")
            else {
                client?.urlProtocol(self, didFailWithError: URLError(.badURL))
                return
            }
            data = Data(#"{"candidates":[{"content":{"parts":[{"fileData":{"mimeType":"application/pdf","fileUri":"https://generativelanguage.googleapis.com/v1beta/files/abc"}}]}}]}"#.utf8)
        case ("GET", "https://generativelanguage.googleapis.com/download/v1beta/files/abc:download?alt=media"):
            data = Data("downloaded bytes".utf8)
        default:
            client?.urlProtocol(self, didFailWithError: URLError(.unsupportedURL))
            return
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

extension GeminiPDFTests {
    @Test func sendsIsolatedCodeExecutionRequestAndDownloadsFile() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [PDFProtocol.self]
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let transport = URLSessionGeminiTransport(session: session)
        let data = try await transport.generatePDF(apiKey: "test", model: "test-model", brief: "Cookie worksheet")
        #expect(data == Data("downloaded bytes".utf8))
    }
}
