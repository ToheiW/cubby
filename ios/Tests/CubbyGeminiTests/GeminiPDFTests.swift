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
            // Preview-by-default (ADR-0018): zero Vault Assets created before explicit save!
            #expect(assets.isEmpty)
            if response == bytes {
                let materialId = try #require(reply.previewMaterialIds.first)
                let material = try #require(store.previewMaterial(id: materialId))
                let version = try #require(material.displayedVersion)
                #expect(try await store.previewPDFData(for: version) == bytes)
                let saved = try await store.savePreviewToVault(materialId: materialId)
                let savedPath = try #require(saved.localFilePath)
                #expect(try Data(contentsOf: URL(fileURLWithPath: savedPath)) == bytes)
            } else {
                #expect(reply.previewMaterialIds.isEmpty)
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
        let deflated = try (payload as NSData).compressed(using: .zlib) as Data
        let deflatedB64 = deflated.base64EncodedString()
        #expect(try parse(#"{"inlineData":{"mimeType":"application/pdf","data":"YWJj"}}"#) == .bytes(payload))
        #expect(try parse(#"{"codeExecutionResult":{"outcome":"OUTCOME_OK","output":"CUBBY_PDF:YWJj"}}"#) == .bytes(payload))
        #expect(try parse(#"{"codeExecutionResult":{"outcome":"OUTCOME_OK","output":"CUBBY_PDF_GZ:\#(deflatedB64)"}}"#) == .bytes(payload))
        #expect(try parse(#"{"fileData":{"mimeType":"application/pdf","fileUri":"https://generativelanguage.googleapis.com/v1beta/files/abc"}}"#) == .file("abc"))
        #expect(!URLSessionGeminiTransport.pdfInstructions.contains("CUBBY_PDF:"))
        #expect(URLSessionGeminiTransport.pdfInstructions.contains("pageCompression=1"))
        #expect(URLSessionGeminiTransport.pdfInstructionsWithStdoutFallback.contains("CUBBY_PDF_GZ:"))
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
        #expect(request.timeoutInterval == 600, "PDF request \(request.httpMethod ?? "") needs time for Gemini code execution and delivery")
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
    @Test func previewVersionsRefinementAttachThemeInheritanceTagRestrictionsAndChatDeletionCleanup() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-previews-e2e")
        defer { workspace.cleanup() }

        // Seed existing Theme, existing Tag ("Phonics"), and a Lesson with that Theme
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_theme",
            argumentsJSON: #"{"name":"Autumn","icon":"leaf","color":"orange"}"#
        )
        let theme = try #require(try await workspace.client.library().themes.first)
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Leaf Letter Hunt",
                  "aims_markdown": "Match initial sounds.",
                  "theme_ids": ["\(theme.id)"],
                  "tag_names": ["Phonics"]
                }
                """
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)

        let v1Bytes = try worksheet()
        var v2Bytes = try worksheet()
        v2Bytes.append(Data("\n% v2\n".utf8))
        var v3Bytes = try worksheet()
        v3Bytes.append(Data("\n% v3\n".utf8))
        var v4Bytes = try worksheet()
        v4Bytes.append(Data("\n% v4-from-v1\n".utf8))

        let call = GeminiFunctionCall(
            id: "ws-1",
            name: "generate_pdf_asset",
            argumentsJSON: #"{"title":"Leaf Phonics Sheet","brief":"Draw 4 leaves with letters.","filename":"leaf-phonics.pdf","tag_names":["phonics","InventedTag"]}"#
        )
        let transport = ScriptedGeminiTransport(turns: [
            .events([.functionCall(call), .completed(finishReason: "STOP")]),
            .events([.textDelta("Here is your worksheet preview!"), .completed(finishReason: "STOP")]),
        ])
        transport.pdfResponse = v1Bytes

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: nil))
        store.draftText = "Make a phonics worksheet"
        await store.sendDraft()

        // Zero Assets in Vault before explicit Save/Attach!
        #expect(try await workspace.client.library().assets.isEmpty)

        let reply = try #require(store.messages.last)
        let materialId = try #require(reply.previewMaterialIds.first)
        let threadId = try #require(store.activeThreadId)

        // Regenerate -> V2, Regenerate -> V3
        transport.pdfResponse = v2Bytes
        await store.regeneratePreview(materialId: materialId)
        transport.pdfResponse = v3Bytes
        await store.regeneratePreview(materialId: materialId)
        #expect(store.previewMaterial(id: materialId)?.positionLabel == "Version 3 of 3")

        // Navigate back to V1 and Refine -> creates V4 labelled "Refined from V1", keeping V2 & V3!
        await store.showPreviousVersion(materialId: materialId)
        await store.showPreviousVersion(materialId: materialId)
        #expect(store.previewMaterial(id: materialId)?.positionLabel == "Version 1 of 3")

        transport.pdfResponse = v4Bytes
        await store.refinePreview(materialId: materialId, instructions: "Make the letters larger")
        let afterRefine = try #require(store.previewMaterial(id: materialId))
        #expect(afterRefine.positionLabel == "Version 4 of 4")
        #expect(afterRefine.versions.count == 4)
        #expect(afterRefine.displayedVersion?.sourceLabel == "Refined from V1")
        #expect(try await workspace.client.library().assets.isEmpty)

        // Save V4 to Vault -> creates Asset with V4 bytes, resolves existing Tag ("Phonics") only!
        let savedV4 = try await store.savePreviewToVault(materialId: materialId)
        #expect(savedV4.tags.map(\.name) == ["Phonics"])
        let savedPath = try #require(savedV4.localFilePath)
        #expect(try Data(contentsOf: URL(fileURLWithPath: savedPath)) == v4Bytes)

        // Attach V4 to source Lesson -> reuses saved Asset (ZERO duplicate!) and inherits Lesson Theme!
        let attachedV4 = try await store.attachPreviewToLesson(materialId: materialId)
        #expect(attachedV4.id == savedV4.id)
        #expect(attachedV4.themeIds.contains(theme.id))
        #expect(attachedV4.lessonIds.contains(lesson.id))
        #expect(try await workspace.client.library().assets.count == 1)

        // Navigate to V2 and Save -> creates a SEPARATE Asset!
        await store.showPreviousVersion(materialId: materialId)
        await store.showPreviousVersion(materialId: materialId)
        #expect(store.previewMaterial(id: materialId)?.displayedVersion?.versionNumber == 2)
        let savedV2 = try await store.savePreviewToVault(materialId: materialId)
        #expect(savedV2.id != savedV4.id)
        #expect(try await workspace.client.library().assets.count == 2)

        // Reopen offline -> previews persist across launches!
        let v1FilePath = try #require(store.previewMaterial(id: materialId)?.versions.first?.localFilePath)
        #expect(FileManager.default.fileExists(atPath: v1FilePath))

        let reopened = GeminiStore(
            client: workspace.client,
            transport: ScriptedGeminiTransport(turns: []),
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        reopened.isOffline = true
        await reopened.load()
        #expect(reopened.previewMaterial(id: materialId)?.versions.count == 4)

        // Delete Planning Chat -> removes preview files on disk while preserving saved Vault Assets!
        await reopened.deleteThread(threadId)
        #expect(!FileManager.default.fileExists(atPath: v1FilePath))
        #expect(try await workspace.client.library().assets.count == 2)
    }

    @Test func htmlRenderPreviewByDefaultExplicitSaveNewTagsNegationAndFailedSaveRetry() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-html-and-explicit")
        defer { workspace.cleanup() }

        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_theme",
            argumentsJSON: #"{"name":"Shapes","icon":"square","color":"blue"}"#
        )
        let theme = try #require(try await workspace.client.library().themes.first)
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Triangle Hunt",
                  "aims_markdown": "Find triangles in the classroom.",
                  "theme_ids": ["\(theme.id)"],
                  "tag_names": ["Geometry"]
                }
                """
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)

        let renderer = StubA4PdfRenderer()
        renderer.stubPDFData = try worksheet()

        // 1. HTML->PDF with negated save ("print without saving to the vault") -> preview-by-default (zero Assets!)
        // Even if model passes allow_new_tags: true without teacher instruction, unknown tags are NOT created.
        let htmlCall = GeminiFunctionCall(
            id: "html-1",
            name: GeminiMCPHost.renderHTMLToPDFAssetToolName,
            argumentsJSON: #"{"title":"Triangle Hunt HTML","html":"<h1>Triangles</h1>","filename":"triangles.pdf","tag_names":["geometry","SneakyTag"],"allow_new_tags":true}"#
        )
        // 2. Explicit attach + explicit new tag instruction -> saves directly, attaches to source Lesson, creates new tag!
        let explicitCall = GeminiFunctionCall(
            id: "direct-save-1",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Triangle Homework","brief":"Draw 3 triangles.","filename":"triangle-hw.pdf","tag_names":["geometry","TakeHome"],"lesson_id":"\#(lesson.id)"}"#
        )

        let transport = ScriptedGeminiTransport(turns: [
            .events([.functionCall(htmlCall), .completed(finishReason: "STOP")]),
            .events([.textDelta("Preview ready for printing."), .completed(finishReason: "STOP")]),
            .events([.functionCall(explicitCall), .completed(finishReason: "STOP")]),
            .events([.textDelta("Saved and attached Triangle Homework."), .completed(finishReason: "STOP")]),
        ])
        transport.pdfResponse = try worksheet()

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: renderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: nil))
        store.draftText = "Render an HTML worksheet to print without saving to the vault"
        await store.sendDraft()

        #expect(renderer.renderedHTMLDocuments.count == 1)
        #expect(try await workspace.client.library().assets.isEmpty)
        let firstReply = try #require(store.messages.last(where: { $0.role == .model }))
        let htmlMaterialId = try #require(firstReply.previewMaterialIds.first)

        // Failed attach (bad lesson ID) leaves preview intact for retry!
        await #expect(throws: GeminiPreviewError.self) {
            _ = try await store.attachPreviewToLesson(materialId: htmlMaterialId, lessonId: "nonexistent-lesson-id")
        }
        let stillIntact = try #require(store.previewMaterial(id: htmlMaterialId))
        #expect(stillIntact.displayedVersion?.savedAssetId == nil)
        #expect(try await workspace.client.library().assets.isEmpty)

        // Retry save succeeds cleanly with exact rendered bytes and drops SneakyTag!
        let retriedSave = try await store.savePreviewToVault(materialId: htmlMaterialId)
        #expect(retriedSave.tags.map(\.name) == ["Geometry"])
        let retriedPath = try #require(retriedSave.localFilePath)
        #expect(try Data(contentsOf: URL(fileURLWithPath: retriedPath)) == renderer.stubPDFData)

        // Explicit attach + explicit new tag instruction creates Asset directly with TakeHome tag & inherited Theme!
        store.draftText = "Make Triangle Homework, attach it to this lesson, and create a new tag TakeHome"
        await store.sendDraft()
        let library = try await workspace.client.library()
        let hw = try #require(library.assets.first(where: { $0.title == "Triangle Homework" }))
        #expect(hw.lessonIds.contains(lesson.id))
        #expect(hw.themeIds.contains(theme.id))
        #expect(hw.tags.map(\.name).contains("TakeHome"))
        #expect(hw.tags.map(\.name).contains("Geometry"))
    }

    @Test @MainActor func pdfTurnSkipsSummaryRoundUsesFlashModelStabilizesPromptAndPrunesHistory() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-pdf-tokens")
        defer { workspace.cleanup() }

        let pdfBytes = try worksheet()
        let call = GeminiFunctionCall(
            id: "ws-fast",
            name: GeminiMCPHost.generatePDFToolName,
            argumentsJSON: #"{"title":"Shapes","brief":"Draw 3 big circles."}"#
        )
        let vaultCall = GeminiFunctionCall(
            id: "vault-1",
            name: "get_vault_overview",
            argumentsJSON: "{}"
        )
        let transport = ScriptedGeminiTransport(turns: [
            // Turn 1: standalone PDF preview -> should complete in ONE streamGenerateContent request!
            .events([.functionCall(call), .completed(finishReason: "STOP")]),
            // Turn 2 (with shortcut): regular text reply to compare static systemInstruction
            .events([.textDelta("Shortcut reply"), .completed(finishReason: "STOP")]),
            // Turn 3 (with photo attachment + Vault tool call): Round 0 gets inlineData, Round 1 strips it!
            .events([.functionCall(vaultCall), .completed(finishReason: "STOP")]),
            .events([.textDelta("Done inspecting photo"), .completed(finishReason: "STOP")]),
        ])
        transport.pdfResponse = pdfBytes
        transport.models = ["gemini-4-hydrogen", "gemini-2.5-flash", "gemini-3.8-flash"]

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        await store.refreshModels()
        #expect(store.modelName == "gemini-4-hydrogen")
        #expect(store.preferredPDFModel(fallback: "gemini-4-hydrogen") == "gemini-3.8-flash")

        // #1 + Flash model: standalone PDF skips post-PDF summary round and uses Flash for makePDF.
        store.draftText = "Make a circle tracing worksheet"
        await store.sendDraft()
        #expect(transport.recordedRequests.count == 1)
        #expect(transport.pdfModels == ["gemini-3.8-flash"])
        let pdfReply = try #require(store.messages.last(where: { $0.role == .model }))
        #expect(pdfReply.previewMaterialIds.count == 1)
        #expect(!pdfReply.text.isEmpty)

        // #2: mobile instructions allow skipping get_vault_overview for standalone preview PDFs.
        #expect(transport.recordedRequests[0].systemInstruction.contains("skip get_vault_overview"))

        // #6: shortcut guidance goes in user turn so systemInstruction stays byte-identical.
        store.startNewThread()
        store.applyShortcut(.flashcards)
        await store.sendDraft()
        #expect(transport.recordedRequests.count == 2)
        #expect(transport.recordedRequests[1].systemInstruction == transport.recordedRequests[0].systemInstruction)
        let shortcutUserTurn = try #require(transport.recordedRequests[1].contents.last)
        let shortcutTexts = shortcutUserTurn.parts.compactMap { part -> String? in
            if case .text(let text) = part { return text }
            return nil
        }
        #expect(shortcutTexts.contains(where: { $0.contains(PlanningShortcut.flashcards.formatGuidance) }))

        // #8a: inlineData is sent in Round 0 and stripped in Round 1 of a multi-round tool loop.
        let photo = ComposerImageAttachment(
            mimeType: "image/jpeg",
            data: Data([0xFF, 0xD8, 0xFF, 0xE0]),
            displayName: "sketch.jpg"
        )
        store.pendingAttachments.append(photo)
        store.draftText = "Check my Vault and turn this sketch into notes"
        await store.sendDraft()
        #expect(transport.recordedRequests.count == 4)
        let round0HasInline = transport.recordedRequests[2].contents.flatMap(\.parts).contains {
            if case .inlineData = $0 { return true }
            return false
        }
        let round1HasInline = transport.recordedRequests[3].contents.flatMap(\.parts).contains {
            if case .inlineData = $0 { return true }
            return false
        }
        #expect(round0HasInline)
        #expect(!round1HasInline)

        // #8b: buildHistoryContents deduplicates identical PlanningContext and caps history length.
        let ctx = PlanningContextSnapshot(
            vaultId: "v1",
            lessonId: "l1",
            lessonTitle: "Shapes",
            aimsMarkdown: "Recognize circles",
            themeIds: [],
            themeNames: [],
            lessonTags: [],
            requiredProps: [],
            slot: nil,
            standaloneAssets: [],
            assetGroups: [],
            selectedAssetIds: []
        )
        var history: [GeminiChatMessage] = []
        for idx in 0..<15 {
            history.append(GeminiChatMessage(threadId: "t1", role: .user, text: "Prompt \(idx)", sentContext: ctx))
            history.append(GeminiChatMessage(threadId: "t1", role: .model, text: "Reply \(idx)"))
        }
        let built = GeminiStore.buildHistoryContents(
            from: history,
            activeContextText: ctx.formattedPromptContext(),
            maxHistoryMessages: 20
        )
        #expect(built.count == 20)
        let repeatedContextCount = built.flatMap(\.parts).filter {
            if case .text(let t) = $0 { return t == ctx.formattedPromptContext() }
            return false
        }.count
        #expect(repeatedContextCount == 0)

        let builtWithoutActive = GeminiStore.buildHistoryContents(
            from: history,
            activeContextText: nil,
            maxHistoryMessages: 20
        )
        let dedupedContextCount = builtWithoutActive.flatMap(\.parts).filter {
            if case .text(let t) = $0 { return t == ctx.formattedPromptContext() }
            return false
        }.count
        #expect(dedupedContextCount == 1)
    }

    @Test @MainActor func dynamicToolGroupsThinkingLevelHTMLFirstToggleAndCompactHistoryWorkEndToEnd() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-aggressive-tokens")
        defer { workspace.cleanup() }

        let pdfBytes = try worksheet()
        let renderer = StubA4PdfRenderer()
        renderer.stubPDFData = pdfBytes

        let enableClassroomCall = GeminiFunctionCall(
            id: "enable-1",
            name: GeminiMCPHost.enableToolGroupToolName,
            argumentsJSON: #"{"groups":["classroom"]}"#
        )
        let htmlPdfCall = GeminiFunctionCall(
            id: "html-fast-1",
            name: GeminiMCPHost.renderHTMLToPDFAssetToolName,
            argumentsJSON: #"{"title":"Parent Letter","html":"<h1>Hello Families</h1>","filename":"letter.pdf"}"#
        )
        let transport = ScriptedGeminiTransport(turns: [
            // Turn 1: general prompt -> starts with only core tools; calls enable_tool_group(["classroom"]) -> Round 1 gets classroom tools!
            .events([.functionCall(enableClassroomCall), .completed(finishReason: "STOP")]),
            .events([.textDelta("Classroom tools loaded."), .completed(finishReason: "STOP")]),
            // Turn 2 (HTML-first ON): single-round HTML PDF skips summary round!
            .events([.functionCall(htmlPdfCall), .completed(finishReason: "STOP")]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: renderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        // Default thinking level is .low and HTML-first is false.
        #expect(store.thinkingLevel == .low)
        #expect(!store.preferLocalHTMLPDF)

        // Change thinking level to .minimal and enable HTML-first local PDF; verify persistence across reload.
        await store.selectThinkingLevel(.minimal)
        await store.setPreferLocalHTMLPDF(true)
        let reopened = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
            pdfRenderer: renderer,
            chatDatabase: workspace.chatDatabase
        )
        await reopened.load()
        #expect(reopened.thinkingLevel == .minimal)
        #expect(reopened.preferLocalHTMLPDF)

        // #1: General prompt starts with only core tools (no classroom/calendar/printing schemas),
        // then dynamically unlocks classroom tools after enable_tool_group.
        reopened.draftText = "Help me organize ideas"
        await reopened.sendDraft()
        #expect(transport.recordedRequests.count == 2)
        let round0ToolNames = Set(transport.recordedRequests[0].tools.map(\.name))
        let round1ToolNames = Set(transport.recordedRequests[1].tools.map(\.name))
        #expect(round0ToolNames.count <= 10)
        #expect(round0ToolNames.contains(GeminiMCPHost.enableToolGroupToolName))
        #expect(!round0ToolNames.contains("get_classroom_roster"))
        #expect(round1ToolNames.contains("get_classroom_roster"))

        // Thinking level reaches request and encodes into REST JSON for Gemini 4 models.
        #expect(transport.recordedRequests[0].thinkingLevel == "MINIMAL")
        let encodedBody = try URLSessionGeminiTransport.encodeRequestBody(transport.recordedRequests[0])
        let encodedJSON = try #require(JSONSerialization.jsonObject(with: encodedBody) as? [String: Any])
        let genConfig = try #require(encodedJSON["generationConfig"] as? [String: Any])
        let thinkingConfig = try #require(genConfig["thinkingConfig"] as? [String: Any])
        #expect(thinkingConfig["thinkingLevel"] as? String == "MINIMAL")

        // HTML-first toggle instructs preferring render_html_to_pdf_asset and skips post-PDF summary round.
        #expect(transport.recordedRequests[0].systemInstruction.contains("prefer render_html_to_pdf_asset"))
        reopened.startNewThread()
        reopened.draftText = "Write a parent letter for Friday"
        await reopened.sendDraft()
        #expect(transport.recordedRequests.count == 3)
        #expect(renderer.renderedHTMLDocuments.count == 1)
        let htmlReply = try #require(reopened.messages.last(where: { $0.role == .model }))
        #expect(htmlReply.previewMaterialIds.count == 1)
        #expect(!htmlReply.text.isEmpty)

        // #8: Default history window is 8 messages and trims older verbose assistant replies.
        let longReply = String(repeating: "A", count: 1_200)
        var longHistory: [GeminiChatMessage] = []
        for idx in 0..<8 {
            longHistory.append(GeminiChatMessage(threadId: "t", role: .user, text: "Q\(idx)"))
            longHistory.append(GeminiChatMessage(threadId: "t", role: .model, text: longReply))
        }
        let compacted = GeminiStore.buildHistoryContents(from: longHistory)
        #expect(compacted.count == 8)
        let olderModelText: String? = {
            if case .text(let t) = compacted[1].parts.first { return t }
            return nil
        }()
        let latestModelText: String? = {
            if case .text(let t) = compacted[7].parts.first { return t }
            return nil
        }()
        #expect(olderModelText?.contains("[earlier reply trimmed]") == true)
        #expect(latestModelText == longReply)

        // Oversized tool JSON is compacted safely.
        let oversized = String(repeating: "x", count: 12_000)
        let compactedTool = GeminiStore.compactToolResponseJSON(oversized, maxChars: 200)
        #expect(compactedTool.contains("\"truncated\":true"))
        #expect(compactedTool.count < 600)
    }
}
