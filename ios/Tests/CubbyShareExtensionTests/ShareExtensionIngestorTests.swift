import CubbyShareExtensionCore
import CubbyShareStaging
import Foundation
import os
import Testing
import UniformTypeIdentifiers

/// Thin OS-seam stub simulating iOS `NSItemProvider.loadFileRepresentation` lifecycle: delivers an
/// ephemeral temp URL on a background queue and immediately deletes the temp file once the
/// completion handler returns (proving synchronous disk-to-disk copying inside `autoreleasepool`).
private final class EphemeralFileRepresentationProvider: ShareFileRepresentationProvider {
    let suggestedName: String?
    let registeredTypeIdentifiers: [String]
    private let sourceURL: URL?

    init(sourceURL: URL?, typeIdentifiers: [String], suggestedName: String?) {
        self.sourceURL = sourceURL
        self.registeredTypeIdentifiers = typeIdentifiers
        self.suggestedName = suggestedName
    }

    func hasItemConformingToTypeIdentifier(_ typeIdentifier: String) -> Bool {
        registeredTypeIdentifiers.contains(typeIdentifier)
    }

    @discardableResult
    func loadFileRepresentation(
        forTypeIdentifier typeIdentifier: String,
        completionHandler: @escaping @Sendable (URL?, (any Error)?) -> Void
    ) -> Progress {
        let progress = Progress(totalUnitCount: 1)
        let sourceURL = self.sourceURL
        DispatchQueue.global(qos: .userInitiated).async {
            guard let sourceURL else {
                completionHandler(nil, nil)
                progress.completedUnitCount = 1
                return
            }
            let ephemeralDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("ephemeral-\(UUID().uuidString)", isDirectory: true)
            let ephemeralURL = ephemeralDir.appendingPathComponent(sourceURL.lastPathComponent)
            do {
                try FileManager.default.createDirectory(
                    at: ephemeralDir,
                    withIntermediateDirectories: true
                )
                try FileManager.default.copyItem(at: sourceURL, to: ephemeralURL)
                defer { try? FileManager.default.removeItem(at: ephemeralDir) }
                completionHandler(ephemeralURL, nil)
            } catch {
                completionHandler(nil, error)
            }
            progress.completedUnitCount = 1
        }
        return progress
    }
}

@Suite("Pure-Swift CubbyShareExtensionCore Ingestor")
struct ShareExtensionIngestorTests {
    @Test func `resolves preferred UTType on real NSItemProvider attachments`() {
        let pdfProvider = NSItemProvider()
        pdfProvider.registerDataRepresentation(
            forTypeIdentifier: UTType.pdf.identifier,
            visibility: .all
        ) { completion in
            completion(Data(), nil)
            return nil
        }
        #expect(
            ShareExtensionIngestor.preferredTypeIdentifier(for: pdfProvider)
                == UTType.pdf.identifier
        )

        let docxId = "org.openxmlformats.wordprocessingml.document"
        let docxProvider = NSItemProvider()
        docxProvider.registerDataRepresentation(forTypeIdentifier: docxId, visibility: .all) {
            completion in
            completion(Data(), nil)
            return nil
        }
        #expect(ShareExtensionIngestor.preferredTypeIdentifier(for: docxProvider) == docxId)

        let emptyProvider = NSItemProvider()
        #expect(ShareExtensionIngestor.preferredTypeIdentifier(for: emptyProvider) == nil)
    }

    @Test func `streams PDF, Office docx, image, and audio representations disk-to-disk before OS temp reclamation`() async throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-share-ext-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let fixturesDir = tempRoot.appendingPathComponent("Fixtures", isDirectory: true)
        try FileManager.default.createDirectory(at: fixturesDir, withIntermediateDirectories: true)

        let pdfURL = fixturesDir.appendingPathComponent("Lesson Plan.pdf")
        let pdfBytes = Data("%PDF-1.4\n%%EOF\n".utf8)
        try pdfBytes.write(to: pdfURL)

        let docxURL = fixturesDir.appendingPathComponent("Parent Letter.docx")
        try Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]).write(to: docxURL)

        let pngURL = fixturesDir.appendingPathComponent("Whiteboard.png")
        try Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]).write(to: pngURL)

        let mp3URL = fixturesDir.appendingPathComponent("Chant.mp3")
        try Data([0x49, 0x44, 0x33, 0x03, 0x00, 0x00]).write(to: mp3URL)

        let providers: [any ShareFileRepresentationProvider] = [
            EphemeralFileRepresentationProvider(
                sourceURL: pdfURL,
                typeIdentifiers: [UTType.pdf.identifier],
                suggestedName: "Lesson Plan"
            ),
            EphemeralFileRepresentationProvider(
                sourceURL: docxURL,
                typeIdentifiers: ["org.openxmlformats.wordprocessingml.document"],
                suggestedName: "Parent Letter.docx"
            ),
            EphemeralFileRepresentationProvider(
                sourceURL: pngURL,
                typeIdentifiers: [UTType.png.identifier],
                suggestedName: "Whiteboard.png"
            ),
            EphemeralFileRepresentationProvider(
                sourceURL: mp3URL,
                typeIdentifiers: [UTType.mp3.identifier],
                suggestedName: "Chant.mp3"
            ),
        ]

        let store = ShareStagingStore(
            rootURL: tempRoot.appendingPathComponent("AppGroup", isDirectory: true),
            darwinNotificationName: "com.cubby.lessonvault.exttest.\(UUID().uuidString)"
        )
        let ingestor = ShareExtensionIngestor(store: store)
        let summary = await ingestor.ingest(providers: providers)

        #expect(summary.failedCount == 0)
        #expect(summary.stagedManifests.count == 4)

        let suggestedNames = Set(summary.stagedManifests.map(\.suggestedFilename))
        #expect(suggestedNames.contains("Lesson Plan.pdf"))
        #expect(suggestedNames.contains("Parent Letter.docx"))
        #expect(suggestedNames.contains("Whiteboard.png"))
        #expect(suggestedNames.contains("Chant.mp3"))

        let scan = try store.scanAndQuarantineCorruptEntries()
        #expect(scan.validItems.count == 4)
        #expect(scan.quarantinedEntryNames.isEmpty)
        let stagedPdf = try #require(
            scan.validItems.first { $0.manifest.suggestedFilename == "Lesson Plan.pdf" }
        )
        #expect(try Data(contentsOf: stagedPdf.payloadFileURL) == pdfBytes)
    }

    @Test func `counts empty unsupported provider as failure while staging valid sibling`() async throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-share-ext-mixed-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let pdfURL = tempRoot.appendingPathComponent("Worksheet.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: pdfURL)

        let validProvider = EphemeralFileRepresentationProvider(
            sourceURL: pdfURL,
            typeIdentifiers: [UTType.pdf.identifier],
            suggestedName: "Worksheet.pdf"
        )
        let emptyProvider = EphemeralFileRepresentationProvider(
            sourceURL: nil,
            typeIdentifiers: [],
            suggestedName: nil
        )

        let store = ShareStagingStore(
            rootURL: tempRoot.appendingPathComponent("AppGroup", isDirectory: true),
            darwinNotificationName: "com.cubby.lessonvault.exttest.\(UUID().uuidString)"
        )
        let ingestor = ShareExtensionIngestor(store: store)
        let summary = await ingestor.ingest(providers: [emptyProvider, validProvider])

        #expect(summary.failedCount == 1)
        #expect(summary.stagedManifests.count == 1)
        #expect(summary.stagedManifests.first?.suggestedFilename == "Worksheet.pdf")
    }

    @Test func `cancelling ingestion task cancels underlying Progress and stops before remaining providers`() async throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-share-ext-cancel-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let cancelledProgressFlag = OSAllocatedUnfairLock(initialState: false)
        let startedLoading = OSAllocatedUnfairLock(initialState: false)
        let secondProviderCalled = OSAllocatedUnfairLock(initialState: false)

        final class HangingProvider: ShareFileRepresentationProvider {
            let suggestedName: String? = "Slow.pdf"
            let registeredTypeIdentifiers: [String] = [UTType.pdf.identifier]
            let onStart: @Sendable () -> Void
            let onCancel: @Sendable () -> Void

            init(onStart: @escaping @Sendable () -> Void, onCancel: @escaping @Sendable () -> Void) {
                self.onStart = onStart
                self.onCancel = onCancel
            }

            func hasItemConformingToTypeIdentifier(_ typeIdentifier: String) -> Bool {
                typeIdentifier == UTType.pdf.identifier
            }

            @discardableResult
            func loadFileRepresentation(
                forTypeIdentifier typeIdentifier: String,
                completionHandler: @escaping @Sendable (URL?, (any Error)?) -> Void
            ) -> Progress {
                let progress = Progress(totalUnitCount: 100)
                let onCancel = self.onCancel
                progress.cancellationHandler = {
                    onCancel()
                    // Also fire a late completion after cancellation to verify single-resume safety.
                    completionHandler(nil, CancellationError())
                }
                onStart()
                return progress
            }
        }

        final class SentinelProvider: ShareFileRepresentationProvider {
            let suggestedName: String? = "Second.pdf"
            let registeredTypeIdentifiers: [String] = [UTType.pdf.identifier]
            let onCall: @Sendable () -> Void

            init(onCall: @escaping @Sendable () -> Void) {
                self.onCall = onCall
            }

            func hasItemConformingToTypeIdentifier(_ typeIdentifier: String) -> Bool {
                typeIdentifier == UTType.pdf.identifier
            }

            @discardableResult
            func loadFileRepresentation(
                forTypeIdentifier typeIdentifier: String,
                completionHandler: @escaping @Sendable (URL?, (any Error)?) -> Void
            ) -> Progress {
                onCall()
                completionHandler(nil, nil)
                return Progress(totalUnitCount: 1)
            }
        }

        let hanging = HangingProvider(
            onStart: { startedLoading.withLock { $0 = true } },
            onCancel: { cancelledProgressFlag.withLock { $0 = true } }
        )
        let sentinel = SentinelProvider(
            onCall: { secondProviderCalled.withLock { $0 = true } }
        )

        let store = ShareStagingStore(
            rootURL: tempRoot.appendingPathComponent("AppGroup", isDirectory: true),
            darwinNotificationName: "com.cubby.lessonvault.extcancel.\(UUID().uuidString)"
        )
        let ingestor = ShareExtensionIngestor(store: store)

        let task = Task {
            await ingestor.ingest(providers: [hanging, sentinel])
        }

        for _ in 0..<50 where !startedLoading.withLock({ $0 }) {
            try? await Task.sleep(for: .milliseconds(5))
        }
        #expect(startedLoading.withLock { $0 })

        task.cancel()
        let summary = await task.value

        #expect(cancelledProgressFlag.withLock { $0 })
        #expect(!secondProviderCalled.withLock { $0 })
        #expect(summary.stagedManifests.isEmpty)
    }
}
