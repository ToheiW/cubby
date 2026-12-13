import CubbyClient
import Foundation
import XCTest

/// XCTest suite reserved strictly for `XCTMemoryMetric` measurement (`ADR-0004`, `ADR-0016`)
/// verifying `CubbyShareExtension`'s disk-to-disk `ShareStagingStore` streaming never buffers
/// multi-megabyte shared payloads into heap `Data`.
nonisolated final class ShareExtensionMemoryMetricTests: XCTestCase {
    func testShareStagingDiskToDiskStreamingMemoryMetric() throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-mem-metric-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        // Create a 24 MB source payload on disk via chunked writes (never allocating a 24 MB Data).
        let sourceURL = tempRoot.appendingPathComponent("large-classroom-pack.pdf")
        let targetBytes: Int64 = 24 * 1024 * 1024
        FileManager.default.createFile(atPath: sourceURL.path, contents: nil)
        let writer = try FileHandle(forWritingTo: sourceURL)
        defer { try? writer.close() }

        let pdfHeader = Data("%PDF-1.4\n".utf8)
        try writer.write(contentsOf: pdfHeader)
        let chunk = Data(repeating: 0x41, count: 1024 * 1024)
        var written = Int64(pdfHeader.count)
        while written < targetBytes {
            let remaining = Int(min(Int64(chunk.count), targetBytes - written))
            if remaining == chunk.count {
                try writer.write(contentsOf: chunk)
            } else {
                try writer.write(contentsOf: chunk.prefix(remaining))
            }
            written += Int64(remaining)
        }
        try writer.close()

        let stagingRoot = tempRoot.appendingPathComponent("StagingGroup", isDirectory: true)
        let store = ShareStagingStore(
            rootURL: stagingRoot,
            darwinNotificationName: "com.cubby.lessonvault.memmetric.\(UUID().uuidString)"
        )

        let options = XCTMeasureOptions()
        options.iterationCount = 3

        measure(metrics: [XCTMemoryMetric()], options: options) {
            do {
                let manifest = try store.stageFile(
                    from: sourceURL,
                    suggestedFilename: "large-classroom-pack.pdf",
                    utTypeIdentifier: "com.adobe.pdf",
                    postNotification: false
                )
                XCTAssertEqual(manifest.byteSize, targetBytes)
                try store.removeStagedItem(id: manifest.id)
            } catch {
                XCTFail("Disk-to-disk ShareStagingStore copy failed: \(error.localizedDescription)")
            }
        }
    }
}
