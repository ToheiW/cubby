import CubbyClient
import Foundation
import Testing

@Suite("CubbyClient Asset File Replacement")
struct AssetReplacementClientTests {
    private static let minimalPdfA = Data("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".utf8)
    private static let minimalPdfB = Data("%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n%%EOF\n".utf8)
    // Minimal valid 1x1 PNG header + bytes
    private static let minimalPng = Data([
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
        0xDE, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
        0x44, 0xAE, 0x42, 0x60, 0x82,
    ])

    @Test func `inspectAssetReplacement reports affected lessons, duplicates, format changes, and identical no-op`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-replace-preflight")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        _ = try await client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Shapes Circle Time","aims_markdown":"Explore circles."}"#
        )
        _ = try await client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Shapes Art Station","aims_markdown":"Cut and paste shapes."}"#
        )
        let lessons = try await client.library().lessons
        let lessonA = try #require(lessons.first(where: { $0.title == "Shapes Circle Time" }))
        let lessonB = try #require(lessons.first(where: { $0.title == "Shapes Art Station" }))

        let target = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "shapes-v1.pdf",
                pdfBytes: Self.minimalPdfA,
                title: "Shapes Cards",
                notesMarkdown: "Keep laminated.",
                themeIds: [],
                tagNames: ["Worksheet"],
                lessonId: lessonA.id,
                groupId: nil,
                allowNewTags: true
            )
        )
        _ = try await client.linkAssetToLesson(assetId: target.id, lessonId: lessonB.id)
        _ = try await client.setAssetAlreadyMade(assetId: target.id, alreadyMade: true)

        // Create another Asset holding minimalPdfB so duplicate detection triggers.
        let otherAsset = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "other-shapes.pdf",
                pdfBytes: Self.minimalPdfB,
                title: "Backup Shapes",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )

        // 1. Self-identical preflight + replace is a safe no-op that preserves Already Made.
        let identicalPreflight = try await client.inspectAssetReplacement(
            assetId: target.id,
            source: .bytes(filename: "shapes-v1.pdf", bytes: Self.minimalPdfA)
        )
        #expect(identicalPreflight.isIdenticalToCurrent)
        #expect(identicalPreflight.alreadyMade)
        #expect(identicalPreflight.hasPrepProgressToReset)
        #expect(identicalPreflight.affectedLessons.count == 2)
        #expect(identicalPreflight.affectsOtherLessons(contextLessonId: lessonA.id))

        let noOpResult = try await client.replaceAssetFile(
            assetId: target.id,
            source: .bytes(filename: "shapes-v1.pdf", bytes: Self.minimalPdfA),
            resetPrepProgress: true
        )
        #expect(noOpResult.unchanged)
        #expect(!noOpResult.clearedAlreadyMade)
        #expect(noOpResult.asset.alreadyMade)

        // 2. Replacement matching another Asset surfaces non-blocking duplicate match and resets Already Made.
        let dupPreflight = try await client.inspectAssetReplacement(
            assetId: target.id,
            source: .bytes(filename: "shapes-v2.pdf", bytes: Self.minimalPdfB)
        )
        #expect(!dupPreflight.isIdenticalToCurrent)
        #expect(!dupPreflight.changesFileKind)
        #expect(dupPreflight.matchingOtherAssets.contains(where: { $0.assetId == otherAsset.id }))

        let replacedPdf = try await client.replaceAssetFile(
            assetId: target.id,
            source: .bytes(filename: "shapes-v2.pdf", bytes: Self.minimalPdfB),
            resetPrepProgress: true
        )
        #expect(!replacedPdf.unchanged)
        #expect(replacedPdf.asset.id == target.id)
        #expect(replacedPdf.asset.title == "Shapes Cards")
        #expect(replacedPdf.asset.notesMarkdown == "Keep laminated.")
        #expect(replacedPdf.asset.filename == "shapes-v2.pdf")
        #expect(replacedPdf.previousFilename == "shapes-v1.pdf")
        #expect(replacedPdf.clearedAlreadyMade)
        #expect(!replacedPdf.asset.alreadyMade)
        #expect(replacedPdf.affectedLessons.count == 2)
        #expect(Set(replacedPdf.asset.lessonIds) == Set([lessonA.id, lessonB.id]))
        let newPath = try #require(replacedPdf.asset.localFilePath)
        #expect(try Data(contentsOf: URL(fileURLWithPath: newPath)) == Self.minimalPdfB)

        // 3. Cross-format replacement from a filePath (.pdf -> .png) preserving Already Made when resetPrepProgress == false.
        _ = try await client.setAssetAlreadyMade(assetId: target.id, alreadyMade: true)
        let pngURL = tempDir.url.appendingPathComponent("shapes-board.png")
        try Self.minimalPng.write(to: pngURL)

        let crossFormatPreflight = try await client.inspectAssetReplacement(
            assetId: target.id,
            source: .filePath(path: pngURL.path)
        )
        #expect(crossFormatPreflight.changesFileKind)
        #expect(crossFormatPreflight.currentKind == .pdf)
        #expect(crossFormatPreflight.proposed.kind == .image)

        let crossFormatResult = try await client.replaceAssetFile(
            assetId: target.id,
            source: .filePath(path: pngURL.path),
            resetPrepProgress: false
        )
        #expect(!crossFormatResult.unchanged)
        #expect(crossFormatResult.asset.kind == .image)
        #expect(crossFormatResult.asset.filename == "shapes-board.png")
        #expect(!crossFormatResult.clearedAlreadyMade)
        #expect(crossFormatResult.asset.alreadyMade)
    }

    @Test func `inspectAssetReplacement and replaceAssetFile reject text-only Assets`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-replace-text")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.mcpCallToolJSON(
            name: "create_text_asset",
            argumentsJSON: #"{"title":"Circle Song Lyrics","notes_markdown":"Sing twice."}"#
        )
        let textAsset = try #require(try await client.library().assets.first(where: { $0.title == "Circle Song Lyrics" }))
        #expect(textAsset.kind == .text)

        await #expect(throws: CubbyFfiError.self) {
            _ = try await client.inspectAssetReplacement(
                assetId: textAsset.id,
                source: .bytes(filename: "lyrics.pdf", bytes: Self.minimalPdfA)
            )
        }
        await #expect(throws: CubbyFfiError.self) {
            _ = try await client.replaceAssetFile(
                assetId: textAsset.id,
                source: .bytes(filename: "lyrics.pdf", bytes: Self.minimalPdfA),
                resetPrepProgress: true
            )
        }
    }
}
