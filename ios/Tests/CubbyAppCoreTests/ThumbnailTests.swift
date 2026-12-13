import CoreGraphics
@testable import CubbyAppCore
import CubbyClient
import CubbySync
import Foundation
import Testing

private actor RecordingRenderer: ThumbnailRendererPort {
    private(set) var files: [URL] = []

    func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        files.append(url)
        return nil
    }
}

private actor DelayedRenderer: ThumbnailRendererPort {
    private(set) var files: [URL] = []
    private var pending: [CheckedContinuation<Void, Never>] = []
    private(set) var peak = 0
    private var finished = false

    func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        files.append(url)
        if url.lastPathComponent.hasPrefix("slow") {
            if !finished {
                await withCheckedContinuation { continuation in
                    pending.append(continuation)
                    peak = max(peak, pending.count)
                }
            }
            return CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 0,
                             space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)?.makeImage()
        }
        return nil
    }

    func finish() {
        finished = true
        for continuation in pending { continuation.resume() }
        pending.removeAll()
    }

    func waitForStarts(_ count: Int) async throws {
        let deadline = ContinuousClock.now + .seconds(5)
        while files.count < count && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(5))
        }
        try #require(files.count >= count)
    }
}

private func worksheet(_ name: String, in directory: OperateTestTempDir) throws -> ThumbnailRequest {
    let url = directory.url.appendingPathComponent(name)
    try Data([1]).write(to: url)
    return ThumbnailRequest(path: url.path, vaultURL: directory.url, pixelSize: CGSize(width: 112, height: 144))
}

struct ThumbnailTests {
    @Test func lateThumbnailCannotReplaceRecycledRowsBadge() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = DelayedRenderer()
        let service = ThumbnailService(renderer: renderer)
        let row = ThumbnailPresentation()
        let slow = try worksheet("slow.pdf", in: directory)
        let next = try worksheet("unreadable.doc", in: directory)
        let original = Task { await row.load(slow, visible: true, service: service) }
        try await renderer.waitForStarts(1)
        await row.load(next, visible: true, service: service)
        await renderer.finish()
        await original.value
        #expect(row.image == nil)
    }

    @Test func onlySixVisibleWorksheetsReachRendererAfterLibraryLoadAndRefresh() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = RecordingRenderer()
        let environment = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: directory.url),
            keychainStore: StubOperateKeychainStore(apiKey: nil),
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            thumbnailRenderer: renderer
        )
        defer { environment.stopObservingShareStaging() }
        await environment.bootstrapIfNeeded()
        let client = try #require(environment.client)
        let library = try #require(environment.libraryStore)
        for index in 0..<2000 {
            _ = try await client.saveGeneratedPdfAsset(SaveGeneratedPdfAssetInput(
                filename: "sheet-\(index).pdf", pdfBytes: Data("%PDF-1.4\n\(index)\n%%EOF\n".utf8),
                title: "Sheet \(index)", notesMarkdown: "", themeIds: [], tagNames: [],
                lessonId: nil, groupId: nil
            ))
        }
        await library.load()
        await environment.refreshAllOpenStores()
        #expect(await renderer.files.isEmpty)
        let worksheets = library.standaloneAssets
        #expect(worksheets.count == 2000)
        let viewport = CGRect(x: 0, y: 720, width: 320, height: 432)
        for (index, asset) in worksheets.enumerated() {
            let frame = CGRect(x: 0, y: index * 72, width: 56, height: 72)
            let row = ThumbnailPresentation()
            await row.load(
                ThumbnailRequest(path: try #require(asset.localFilePath), vaultURL: client.vaultURL,
                                 pixelSize: CGSize(width: 112, height: 144)),
                visible: FileThumbnail.isVisible(frame: frame, viewport: viewport),
                service: environment.thumbnailService
            )
        }
        let actual = await renderer.files
        let expected = worksheets[10..<16].compactMap(\.localFilePath).map {
            URL(fileURLWithPath: $0).resolvingSymlinksInPath().standardizedFileURL
        }
        #expect(actual == expected)
    }
}

extension ThumbnailTests {
    @Test func sharedAndSkippedRowsRespectTwoActiveRenders() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = DelayedRenderer()
        let service = ThumbnailService(renderer: renderer)
        let shared = try worksheet("slow-shared.pdf", in: directory)
        let other = try worksheet("slow-other.pdf", in: directory)
        let skipped = try worksheet("skipped.pdf", in: directory)
        let first = Task { try await service.thumbnail(for: shared) }
        let second = Task { try await service.thumbnail(for: other) }
        try await renderer.waitForStarts(2)
        let duplicate = Task { try await service.thumbnail(for: shared) }
        let obsolete = Task { try await service.thumbnail(for: skipped) }
        try await Task.sleep(for: .milliseconds(50))
        obsolete.cancel()
        first.cancel()
        _ = await obsolete.result
        _ = await first.result
        await renderer.finish()
        #expect(try await duplicate.value != nil)
        #expect(try await second.value != nil)
        #expect(await renderer.peak == 2)
        #expect(await renderer.files.map(\.lastPathComponent).sorted() == ["slow-other.pdf", "slow-shared.pdf"])
    }
}

extension ThumbnailTests {
    @Test func missingFilesDirectoriesAndEscapingLinksNeverReachRenderer() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = RecordingRenderer()
        let service = ThumbnailService(renderer: renderer)
        let root = directory.url.appendingPathComponent("Vault")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let folder = root.appendingPathComponent("Folder")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let outside = directory.url.appendingPathComponent("outside.pdf")
        try Data([0]).write(to: outside)
        let link = root.appendingPathComponent("shortcut.pdf")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: outside)
        for file in [outside, link, folder, root.appendingPathComponent("removed.pdf")] {
            let request = ThumbnailRequest(path: file.path, vaultURL: root, pixelSize: CGSize(width: 56, height: 72))
            await #expect(throws: QuickLookPreviewError.self) {
                try await service.thumbnail(for: request)
            }
        }
        #expect(await renderer.files.isEmpty)
    }
}
