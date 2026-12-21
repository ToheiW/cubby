import CoreGraphics
@testable import CubbyAppCore
import CubbyClient
import Foundation
import Testing

private actor CountingThumbnailRenderer: ThumbnailRendererPort {
    private(set) var renderCount = 0

    func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        renderCount += 1
        let width = renderCount
        return CGContext(
            data: nil,
            width: width,
            height: 1,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: 0
        )?.makeImage()
    }
}

@Suite("AssetDetailStore Replace File & Cache Invalidation")
struct AssetDetailReplaceFileTests {
    private static let pdfV1 = Data("%PDF-1.4\n1 0 obj << /V 1 >> endobj\n%%EOF\n".utf8)
    private static let pdfV2 = Data("%PDF-1.4\n1 0 obj << /V 22 >> endobj\n%%EOF\n".utf8)

    @Test func `AssetDetailStore replaces file in place, reloads detail, invokes cache hook, and preserves unsaved draft edits`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-assetdetail-replace")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let saved = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "alphabet-v1.pdf",
                pdfBytes: Self.pdfV1,
                title: "Alphabet Mat",
                notesMarkdown: "Original notes",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )
        _ = try await client.setAssetAlreadyMade(assetId: saved.id, alreadyMade: true)

        var mutatedCount = 0
        var invalidatedPair: (String?, String?)?
        let store = AssetDetailStore(
            assetId: saved.id,
            client: client,
            onVaultDidMutate: {
                mutatedCount += 1
            },
            onAssetFileReplaced: { previousPath, newPath in
                invalidatedPair = (previousPath, newPath)
            }
        )
        await store.load()
        #expect(store.detail?.asset.filename == "alphabet-v1.pdf")
        #expect(store.detail?.asset.alreadyMade == true)

        // Simulate unsaved title edit in progress.
        store.draftTitle = "Alphabet Mat (Draft)"

        let preflight = try await store.inspectReplacement(
            source: .bytes(filename: "alphabet-v2.pdf", bytes: Self.pdfV2)
        )
        #expect(preflight.currentFilename == "alphabet-v1.pdf")
        #expect(preflight.proposed.filename == "alphabet-v2.pdf")
        #expect(!preflight.isIdenticalToCurrent)

        let result = try await store.replaceFile(
            source: .bytes(filename: "alphabet-v2.pdf", bytes: Self.pdfV2),
            resetPrepProgress: true
        )
        #expect(!result.unchanged)
        #expect(store.detail?.asset.filename == "alphabet-v2.pdf")
        #expect(store.detail?.asset.alreadyMade == false)
        #expect(store.draftTitle == "Alphabet Mat (Draft)")
        #expect(store.replaceFeedbackMessage == "File replaced")
        #expect(mutatedCount == 1)
        #expect(invalidatedPair?.0 != nil)
        #expect(invalidatedPair?.1 == store.detail?.asset.localFilePath)
    }

    @Test func `ThumbnailService invalidation forces re-render even for same-path same-size same-mtime replacement`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-thumb-invalidate")
        defer { tempDir.cleanup() }

        let fileURL = tempDir.url.appendingPathComponent("sheet.pdf")
        let fixedDate = Date(timeIntervalSince1970: 1_700_000_000)
        try Data("AAAA".utf8).write(to: fileURL)
        try FileManager.default.setAttributes([.modificationDate: fixedDate], ofItemAtPath: fileURL.path)

        let renderer = CountingThumbnailRenderer()
        let cache = ThumbnailCache(directory: tempDir.url.appendingPathComponent("cache"))
        let service = ThumbnailService(renderer: renderer, cache: cache)
        let request = ThumbnailRequest(
            path: fileURL.path,
            vaultURL: tempDir.url,
            pixelSize: CGSize(width: 100, height: 140)
        )

        let first = try #require(try await service.thumbnail(for: request))
        #expect(first.width == 1)
        #expect(await renderer.renderCount == 1)

        // Second lookup hits cache.
        let cached = try #require(try await service.thumbnail(for: request))
        #expect(cached.width == 1)
        #expect(await renderer.renderCount == 1)

        // Replace with different bytes of identical length and identical mtime, then invalidate.
        try Data("BBBB".utf8).write(to: fileURL)
        try FileManager.default.setAttributes([.modificationDate: fixedDate], ofItemAtPath: fileURL.path)
        await service.invalidate(paths: [fileURL.path])

        let refreshed = try #require(try await service.thumbnail(for: request))
        #expect(refreshed.width == 2)
        #expect(await renderer.renderCount == 2)
    }

    @Test func `AssetFileReplacementController stages external file copy-only, coordinates invalidation, and cleans up temp staging`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-replace-controller")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let saved = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "story-v1.pdf",
                pdfBytes: Self.pdfV1,
                title: "Story Sequence",
                notesMarkdown: "Keep original order",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )

        let externalURL = tempDir.url.appendingPathComponent("story-v2.pdf")
        try Self.pdfV2.write(to: externalURL)

        var invalidatedPaths: [String] = []
        var previewBumpCount = 0
        var vaultMutatedCount = 0
        let detailStore = AssetDetailStore(
            assetId: saved.id,
            client: client,
            onVaultDidMutate: {
                vaultMutatedCount += 1
            }
        )
        await detailStore.load()

        let controller = AssetFileReplacementController(
            detailStore: detailStore,
            onInvalidateThumbnailPaths: { paths in
                invalidatedPaths.append(contentsOf: paths)
            },
            onRefreshLibraryPreviews: {
                previewBumpCount += 1
            }
        )

        await controller.prepareFromImportedFile(externalURL)
        #expect(controller.errorMessage == nil)
        let pending = try #require(controller.pendingReplacement)
        #expect(pending.preflight.currentFilename == "story-v1.pdf")
        #expect(pending.preflight.proposed.filename == "story-v2.pdf")
        let stageDir = try #require(pending.cleanupDirectory)
        #expect(FileManager.default.fileExists(atPath: stageDir.path))

        let result = try await controller.confirmReplacement(pending, resetPrepProgress: true)
        #expect(!result.unchanged)
        #expect(result.asset.filename == "story-v2.pdf")
        #expect(detailStore.detail?.asset.filename == "story-v2.pdf")
        #expect(previewBumpCount == 1)
        #expect(vaultMutatedCount == 1)
        #expect(invalidatedPaths.count == 2)
        // Copy-only guarantee: external file remains untouched.
        #expect(FileManager.default.fileExists(atPath: externalURL.path))

        await controller.dismissPendingReplacement()
        #expect(controller.pendingReplacement == nil)
        #expect(!FileManager.default.fileExists(atPath: stageDir.path))
    }
}
