import CoreGraphics
@testable import CubbyAppCore
import Foundation
import Testing

private actor OfficeRenderer: ThumbnailRendererPort {
    enum Result { case content, unavailable, error, cancellation, replaceWithLink(URL) }
    private let result: Result

    init(_ result: Result = .unavailable) { self.result = result }

    private(set) var files: [URL] = []

    func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        files.append(url)
        switch result {
        case .content:
            return CGContext(data: nil, width: 4, height: 4, bitsPerComponent: 8, bytesPerRow: 0,
                             space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)?.makeImage()
        case let .replaceWithLink(target):
            try FileManager.default.removeItem(at: url)
            try FileManager.default.createSymbolicLink(at: url, withDestinationURL: target)
            return nil
        case .unavailable: return nil
        case .error: throw CocoaError(.fileReadCorruptFile)
        case .cancellation: throw CancellationError()
        }
    }
}

private extension OperateTestTempDir {
    func thumbnailService(_ renderer: any ThumbnailRendererPort) -> ThumbnailService {
        ThumbnailService(renderer: renderer, cache: ThumbnailCache(directory: url.appending(path: "cache")))
    }
}

struct OfficeThumbnailTests {
    // Python zipfile, DEFLATE, one docProps/thumbnail.png (32 × 16 grayscale).
    private let package = Data(base64Encoded: """
        UEsDBBQAAAAIACmPjV23YFYOZQAAAGgAAAAWAAAAZG9jUHJvcHMvdGh1bWJuYWlsLnBuZ+sM8HPn5ZLiYmBg4PX0cAkC0gpA
        LMABJBiCspVagZS+p4tjSMWc5ISElKS0xNTk5w+ePHr28OljcQERITFBUeHpE6ZMmjZx6uR0iVCDSSIMDIGJ8ox2b5bzgozw
        dPVzWeeU0AQAUEsBAhQDFAAAAAgAKY+NXbdgVg5lAAAAaAAAABYAAAAAAAAAAAAAAIABAAAAAGRvY1Byb3BzL3RodW1ibmFpbC5w
        bmdQSwUGAAAAAAEAAQBEAAAAmQAAAAAA
        """, options: .ignoreUnknownCharacters)!

    @Test(arguments: ["docx", "PPTX", "xlsx"])
    func missingNativeContentUsesSavedImage(_ ext: String) async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let file = directory.url.appendingPathComponent("lesson.\(ext)")
        try package.write(to: file)
        let renderer = OfficeRenderer()
        let request = ThumbnailRequest(path: file.path, vaultURL: directory.url, pixelSize: CGSize(width: 16, height: 16))
        let image = try await directory.thumbnailService(renderer).thumbnail(for: request)
        #expect(await renderer.files == [file.resolvingSymlinksInPath()])
        #expect(image?.width == 16)
        #expect(image?.height == 8)
    }

    @Test func unavailableSavedPreviewKeepsOriginalQuickLookAction() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = OfficeRenderer()
        let service = directory.thumbnailService(renderer)
        let preview = QuickLookPreviewStore()
        var encrypted = package
        let central = try #require(package.range(of: Data([0x50, 0x4b, 0x01, 0x02]))).lowerBound
        encrypted[6] = 1
        encrypted[central + 8] = 1
        var corrupt = package
        corrupt[14] ^= 1 // Incorrect CRC in both headers.
        corrupt[central + 16] ^= 1
        var oversized = package
        oversized[25] = 1
        oversized[central + 27] = 1
        let empty = Data([0x50, 0x4b, 5, 6]) + Data(repeating: 0, count: 18)
        for (name, bytes) in [
            ("encrypted.docx", encrypted), ("bad-crc.xlsx", corrupt), ("oversized.pptx", oversized),
            ("absent.docx", empty), ("truncated.pptx", package.prefix(30)),
            ("legacy.doc", package), ("legacy.xls", package), ("legacy.ppt", package)
        ] {
            let file = directory.url.appendingPathComponent(name)
            try bytes.write(to: file)
            let request = ThumbnailRequest(path: file.path, vaultURL: directory.url, pixelSize: CGSize(width: 56, height: 72))
            #expect(try await service.thumbnail(for: request) == nil, "\(name)")
            #expect(await renderer.files.last == file.resolvingSymlinksInPath())
            #expect(preview.present(localFilePath: file.path, title: name, vaultURL: directory.url))
            #expect(preview.activePreviewURL == file.resolvingSymlinksInPath())
        }
    }

    @Test func storedPreviewWorksWhenNativeContentIsUnavailable() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let file = directory.url.appendingPathComponent("slides.pptx")
        // Same image with ZIP_STORED compression.
        let stored = try #require(Data(base64Encoded: """
            UEsDBBQAAAAAACmPjV23YFYOaAAAAGgAAAAWAAAAZG9jUHJvcHMvdGh1bWJuYWlsLnBuZ4lQTkcNChoKAAAADUlIRFIAAAAg
            AAAAEAgAAAAAUmsihQAAAC9JREFUeJxjYGBkYmZhZWPn4OTi5uHl4xcQFBIWERUTl5CUkpaRlZNnGFUwkhQAAFFhHwE+7KcN
            AAAAAElFTkSuQmCCUEsBAhQDFAAAAAAAKY+NXbdgVg5oAAAAaAAAABYAAAAAAAAAAAAAAIABAAAAAGRvY1Byb3BzL3RodW1ibmFp
            bC5wbmdQSwUGAAAAAAEAAQBEAAAAnAAAAAAA
            """, options: .ignoreUnknownCharacters))
        try stored.write(to: file)
        let request = ThumbnailRequest(path: file.path, vaultURL: directory.url, pixelSize: CGSize(width: 32, height: 32))
        let image = try await directory.thumbnailService(OfficeRenderer()).thumbnail(for: request)
        #expect(image?.width == 32)
    }

    @Test func nativeContentAndCancellationTakePriorityOverSavedPreview() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let file = directory.url.appendingPathComponent("worksheet.docx")
        try package.write(to: file)
        let request = ThumbnailRequest(path: file.path, vaultURL: directory.url, pixelSize: CGSize(width: 32, height: 32))
        let cancelled = directory.thumbnailService(OfficeRenderer(.cancellation))
        await #expect(throws: CancellationError.self) { try await cancelled.thumbnail(for: request) }
        let failed = directory.thumbnailService(OfficeRenderer(.error))
        #expect(try await failed.thumbnail(for: request)?.width == 32)
        let nativeFile = directory.url.appendingPathComponent("native.docx")
        try package.write(to: nativeFile)
        let nativeRequest = ThumbnailRequest(path: nativeFile.path, vaultURL: directory.url, pixelSize: request.pixelSize)
        let native = directory.thumbnailService(OfficeRenderer(.content))
        #expect(try await native.thumbnail(for: nativeRequest)?.width == 4)
    }

    @Test func linkSwappedDuringNativeRenderingCannotExposeExternalPreview() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let root = directory.url.appendingPathComponent("Vault")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let file = root.appendingPathComponent("lesson.docx")
        try Data([0]).write(to: file)
        let outside = directory.url.appendingPathComponent("outside.docx")
        try package.write(to: outside)
        let renderer = OfficeRenderer(.replaceWithLink(outside))
        let request = ThumbnailRequest(path: file.path, vaultURL: root, pixelSize: CGSize(width: 32, height: 32))
        await #expect(throws: QuickLookPreviewError.self) {
            try await directory.thumbnailService(renderer).thumbnail(for: request)
        }
    }
}
