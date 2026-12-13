import CoreGraphics
import CubbyClient
import CubbyGemini
import Foundation
import PDFKit
import Testing
import UIKit

@Suite("Simulator Real WebKitA4PdfRenderer Smoke Tests")
struct WebKitA4PdfRendererSmokeTests {
    @Test func `real WKWebView + UIPrintPageRenderer produces non-blank multi-page A4 PDF with extractable text and persists as Asset`() async throws {
        let html = """
            <!DOCTYPE html>
            <html>
            <head>
              <meta charset="utf-8">
              <style>
                body { font-family: -apple-system, sans-serif; color: #111827; }
                .page { page-break-after: always; padding: 24pt; }
                .page:last-child { page-break-after: auto; }
                h1 { color: #10B981; font-size: 24pt; margin-bottom: 12pt; }
                p { font-size: 14pt; line-height: 1.5; }
              </style>
            </head>
            <body>
              <section class="page">
                <h1>Morning Phonics Worksheet — Page One</h1>
                <p>Trace the letter S for Sun, Star, and Snail. 练习字母发音。</p>
              </section>
              <section class="page">
                <h1>Classroom Matching Activity — Page Two</h1>
                <p>Circle the matching weather flashcards and bring your tambourine.</p>
              </section>
            </body>
            </html>
            """

        let renderer = WebKitA4PdfRenderer()
        let pdfData = try await renderer.renderHTMLToA4PDF(html: html, baseURL: nil)
        #expect(!pdfData.isEmpty)

        let document = try #require(PDFDocument(data: pdfData))
        #expect(document.pageCount >= 2)

        for pageIndex in 0 ..< document.pageCount {
            let page = try #require(document.page(at: pageIndex))
            let bounds = page.bounds(for: .mediaBox)
            #expect(abs(bounds.width - A4PaperMetrics.widthPoints) < 1.0)
            #expect(abs(bounds.height - A4PaperMetrics.heightPoints) < 1.0)
        }

        // PDFKit preserves line breaks when a heading wraps.
        let rawText = try #require(document.string)
        let extractedText = rawText.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        #expect(extractedText.contains("Morning Phonics Worksheet"))
        #expect(extractedText.contains("Page One"))
        #expect(extractedText.contains("Classroom Matching Activity"))
        #expect(extractedText.contains("Page Two"))

        // Verify Page 1 rasterizes non-blank ink pixels (not an empty white page).
        let firstPage = try #require(document.page(at: 0))
        #expect(Self.pageContainsNonWhitePixels(firstPage))

        // Persist through the real Rust Vault via CubbyClient.saveGeneratedPdfAsset.
        let tempVaultRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-sim-pdf-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempVaultRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempVaultRoot) }

        let client = try await CubbyClient.openOrCreate(at: tempVaultRoot)
        let savedAsset = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "morning-phonics-worksheet.pdf",
                pdfBytes: pdfData,
                title: "Morning Phonics Worksheet",
                notesMarkdown: "Generated in iOS Simulator smoke test.",
                themeIds: [],
                tagNames: ["Phonics"],
                lessonId: nil,
                groupId: nil
            )
        )

        #expect(savedAsset.kind == .pdf)
        let localPath = try #require(savedAsset.localFilePath)
        let persistedData = try Data(contentsOf: URL(fileURLWithPath: localPath))
        #expect(persistedData == pdfData)
    }

    private static func pageContainsNonWhitePixels(_ page: PDFPage) -> Bool {
        let width = 120
        let height = 170
        let bytesPerRow = width * 4
        var buffer = [UInt8](repeating: 255, count: height * bytesPerRow)

        guard let context = CGContext(
            data: &buffer,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: bytesPerRow,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            return false
        }

        context.setFillColor(UIColor.white.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))

        let mediaBox = page.bounds(for: .mediaBox)
        guard mediaBox.width > 0, mediaBox.height > 0 else { return false }
        context.scaleBy(x: CGFloat(width) / mediaBox.width, y: CGFloat(height) / mediaBox.height)
        page.draw(with: .mediaBox, to: context)

        for index in stride(from: 0, to: buffer.count, by: 4) {
            let r = buffer[index]
            let g = buffer[index + 1]
            let b = buffer[index + 2]
            if r < 245 || g < 245 || b < 245 {
                return true
            }
        }
        return false
    }
}
