import AppIntents
import CubbyAppCore
import CubbyClient
import Foundation
import Testing
import UniformTypeIdentifiers

@MainActor
private final class RecordingHtmlPdfRenderer: PdfRendererPort {
    struct Call: Sendable {
        let html: String
        let baseURL: URL?
    }

    var calls: [Call] = []
    var stubPDFData = Data("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".utf8)
    var errorToThrow: Error?

    func renderHTMLToA4PDF(html: String, baseURL: URL?) async throws -> Data {
        calls.append(Call(html: html, baseURL: baseURL))
        if let errorToThrow {
            throw errorToThrow
        }
        return stubPDFData
    }
}

@MainActor
@Suite("Free-Account HTML -> A4 PDF Inbox Import (onOpenURL & SaveToCubbyInboxIntent)")
struct FreeAccountHtmlToPdfInboxTests {
    private func makeIsolatedDefaults() -> (defaults: UserDefaults, suiteName: String) {
        let suiteName = "com.cubby.test.htmlpdf.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        return (defaults, suiteName)
    }

    @Test("HTMLInboxPayloadExtractor unwraps Gemini fenced HTML, infers titles, and wraps plain text safely")
    func extractorHandlesFencedHTMLAndPlainText() {
        let geminiResponse = """
            Sure! Here is your printable phonics worksheet:

            ```html
            <!DOCTYPE html>
            <html>
            <head><title>SH Sound Practice</title></head>
            <body><h1>SH Sound Practice</h1><p>ship, shell, fish</p></body>
            </html>
            ```

            Let me know if you want another version!
            """

        let extracted = HTMLInboxPayloadExtractor.extractHTML(from: geminiResponse)
        #expect(extracted != nil)
        #expect(extracted?.hasPrefix("<!DOCTYPE html>") == true)
        #expect(extracted?.contains("Let me know") == false)

        let filename = HTMLInboxPayloadExtractor.suggestedPDFFilename(
            html: extracted ?? ""
        )
        #expect(filename == "SH Sound Practice.pdf")

        // Plain text without HTML tags gets safely escaped & wrapped.
        #expect(HTMLInboxPayloadExtractor.extractHTML(from: "2 < 3 & 4 > 1") == nil)
        let wrapped = HTMLInboxPayloadExtractor.preparePrintableHTML(
            from: "2 < 3 & 4 > 1",
            title: "Math Notes"
        )
        #expect(wrapped.contains("<h1>Math Notes</h1>"))
        #expect(wrapped.contains("2 &lt; 3 &amp; 4 &gt; 1"))
    }

    @Test("onOpenURL auto-converts incoming .html file to A4 PDF in Cubby Inbox and cleans temp copy")
    func onOpenURLConvertsHTMLToPDFInInbox() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-openurl-html")
        defer { tempDir.cleanup() }
        let (defaults, suiteName) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let renderer = RecordingHtmlPdfRenderer()
        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil, // Zero App Groups (Free Personal Team)
            pdfRenderer: renderer,
            userDefaults: defaults,
            todayOverride: "2026-10-15"
        )
        defer { environment.stopObservingShareStaging() }

        let docsInbox = tempDir.url
            .appendingPathComponent("Documents", isDirectory: true)
            .appendingPathComponent("Inbox", isDirectory: true)
        try FileManager.default.createDirectory(at: docsInbox, withIntermediateDirectories: true)
        let htmlURL = docsInbox.appendingPathComponent("gemini-sheet.html")
        let htmlSource = """
            <!DOCTYPE html>
            <html>
            <head><title>Weather Sorting Sheet</title></head>
            <body><h1>Weather Sorting</h1><p>Sunny, Rainy, Snowy</p></body>
            </html>
            """
        try Data(htmlSource.utf8).write(to: htmlURL)

        await environment.handleIncomingOpenURL(htmlURL)

        #expect(renderer.calls.count == 1)
        #expect(renderer.calls[0].html.contains("Weather Sorting"))
        #expect(renderer.calls[0].baseURL?.standardizedFileURL == docsInbox.standardizedFileURL)
        #expect(!FileManager.default.fileExists(atPath: htmlURL.path))

        let client = try #require(environment.client)
        let inbox = try await client.inbox()
        #expect(inbox.items.map(\.filename) == ["Weather Sorting Sheet.pdf"])

        #expect(environment.selectedTab == .library)
        #expect(environment.isInboxSheetPresented == true)

        if case .routedToInbox(let filename, _) = environment.lastOpenURLRoutingOutcome {
            #expect(filename == "Weather Sorting Sheet.pdf")
        } else {
            Issue.record("Expected routedToInbox outcome, got \(String(describing: environment.lastOpenURLRoutingOutcome))")
        }
    }

    @Test("onOpenURL falls back to raw Inbox import if HTML rendering fails")
    func onOpenURLFallsBackToRawInboxWhenRenderFails() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-openurl-html-fallback")
        defer { tempDir.cleanup() }
        let (defaults, suiteName) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let renderer = RecordingHtmlPdfRenderer()
        renderer.errorToThrow = PdfRendererError.webViewLoadFailed("Simulated WebView failure")

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil,
            pdfRenderer: renderer,
            userDefaults: defaults,
            todayOverride: "2026-10-15"
        )
        defer { environment.stopObservingShareStaging() }

        let docsInbox = tempDir.url
            .appendingPathComponent("Documents", isDirectory: true)
            .appendingPathComponent("Inbox", isDirectory: true)
        try FileManager.default.createDirectory(at: docsInbox, withIntermediateDirectories: true)
        let htmlURL = docsInbox.appendingPathComponent("fallback-sheet.html")
        try Data("<html><body><h1>Fallback</h1></body></html>".utf8).write(to: htmlURL)

        await environment.handleIncomingOpenURL(htmlURL)

        #expect(renderer.calls.count == 1)
        #expect(!FileManager.default.fileExists(atPath: htmlURL.path))

        let client = try #require(environment.client)
        let inbox = try await client.inbox()
        #expect(inbox.items.map(\.filename) == ["fallback-sheet.html"])
    }

    @Test("SaveToCubbyInboxIntent converts Gemini fenced HTML text and mixed files into Cubby Inbox without App Groups")
    func saveToCubbyInboxIntentHandlesTextAndMixedFiles() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-inbox-intent")
        defer { tempDir.cleanup() }
        let (defaults, suiteName) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let renderer = RecordingHtmlPdfRenderer()
        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let environment = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil, // Zero App Groups (Free Personal Team)
            pdfRenderer: renderer,
            userDefaults: defaults,
            todayOverride: "2026-10-15"
        )
        defer { environment.stopObservingShareStaging() }

        // 1. Shared Gemini chat text with fenced HTML -> auto-converted to A4 PDF.
        let geminiText = """
            Here's your worksheet:
            ```html
            <!DOCTYPE html>
            <html><head><title>Counting Bears</title></head><body><h1>Counting Bears</h1></body></html>
            ```
            """
        let textOutcome = try await SaveToCubbyInboxIntent.execute(
            text: geminiText,
            files: nil,
            title: nil,
            in: environment
        )
        #expect(textOutcome.importedFilenames == ["Counting Bears.pdf"])
        #expect(textOutcome.convertedPDFCount == 1)
        #expect(renderer.calls.count == 1)
        #expect(renderer.calls[0].html.contains("Counting Bears"))

        // 2. Mixed IntentFiles: one .html file + one .pdf file.
        let htmlFile = IntentFile(
            data: Data("<html><body><h1>Animal Habitats</h1></body></html>".utf8),
            filename: "habitats.html",
            type: .html
        )
        let pdfFile = IntentFile(
            data: Data("%PDF-1.4\n%%EOF\n".utf8),
            filename: "Existing-Handout.pdf",
            type: .pdf
        )

        let filesOutcome = try await SaveToCubbyInboxIntent.execute(
            text: nil,
            files: [htmlFile, pdfFile],
            title: nil,
            in: environment
        )
        #expect(filesOutcome.importedFilenames == ["Animal Habitats.pdf", "Existing-Handout.pdf"])
        #expect(filesOutcome.convertedPDFCount == 1)
        #expect(renderer.calls.count == 2)

        let client = try #require(environment.client)
        let inbox = try await client.inbox()
        #expect(
            Set(inbox.items.map(\.filename))
                == Set(["Counting Bears.pdf", "Animal Habitats.pdf", "Existing-Handout.pdf"])
        )

        // 3. Empty input throws a clear error.
        await #expect(throws: SaveToCubbyInboxIntentError.self) {
            _ = try await SaveToCubbyInboxIntent.execute(
                text: "   ",
                files: [],
                title: nil,
                in: environment
            )
        }

        // 4. Sharing into Inbox opens the Library tab + Inbox sheet automatically.
        #expect(environment.selectedTab == .library)
        #expect(environment.isInboxSheetPresented == true)

        // 5. Un-triaged Inbox PDF can be resolved and prepared directly for printing.
        let coordinator = try #require(environment.printCoordinator)
        let countingItem = try #require(inbox.items.first { $0.filename == "Counting Bears.pdf" })
        let target = MobilePrintBatchTarget.inboxFile(
            relativePath: countingItem.relativePath,
            filePath: countingItem.localFilePath,
            title: countingItem.titleSuggestion,
            kind: .pdf
        )
        let resolvedBatch = try await coordinator.resolveBatch(target: target)
        #expect(resolvedBatch.items.count == 1)
        #expect(target.isUnsavedLocalFile == true)
        #expect(resolvedBatch.items[0].title == countingItem.titleSuggestion)

        let preparedSource = try await coordinator.prepareSource(
            for: resolvedBatch.items[0],
            target: target
        )
        #expect(preparedSource.format == .pdf)
        #expect(FileManager.default.fileExists(atPath: preparedSource.url.path))
    }
}
