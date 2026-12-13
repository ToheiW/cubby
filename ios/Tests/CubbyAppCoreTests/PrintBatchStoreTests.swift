import CoreGraphics
import CubbyAppCore
import CubbyClient
import CubbyGemini
import CubbySync
import Foundation
import ImageIO
import os
import PDFKit
import Testing
import UniformTypeIdentifiers

// MARK: - Thin Sendable Fake MobilePrintPort

private nonisolated final class FakeMobilePrintPort: MobilePrintPort, Sendable {
    struct State: Sendable {
        var printers: [ProvisionedPrinter]
        var profiles: [MobilePrintProfile]
        var batch: MobileResolvedPrintBatch
        var statusByPrinterId: [String: MobilePrinterStatus]
        var cachedOfficeURLs: [String: URL]
        var failSubmissionForItemIds: Set<String>
        var submittedJobs: [MobilePreparedPrintJob] = []
        var savedDefaults: [(assetId: String, profileId: String?, patch: MobilePrintSettingsPatch)] = []
        var markedPrepCalls: [(weekStartDate: String, assetIds: [String])] = []
    }

    private let lock: OSAllocatedUnfairLock<State>

    init(
        printers: [ProvisionedPrinter],
        profiles: [MobilePrintProfile] = [],
        batch: MobileResolvedPrintBatch,
        statusByPrinterId: [String: MobilePrinterStatus] = [:],
        cachedOfficeURLs: [String: URL] = [:],
        failSubmissionForItemIds: Set<String> = []
    ) {
        self.lock = OSAllocatedUnfairLock(
            initialState: State(
                printers: printers,
                profiles: profiles,
                batch: batch,
                statusByPrinterId: statusByPrinterId,
                cachedOfficeURLs: cachedOfficeURLs,
                failSubmissionForItemIds: failSubmissionForItemIds
            )
        )
    }

    func setStatus(_ status: MobilePrinterStatus, for printerId: String) {
        lock.withLock { $0.statusByPrinterId[printerId] = status }
    }

    func setFailSubmission(for itemIds: Set<String>) {
        lock.withLock { $0.failSubmissionForItemIds = itemIds }
    }

    var submittedJobs: [MobilePreparedPrintJob] {
        lock.withLock { $0.submittedJobs }
    }

    var savedDefaults: [(assetId: String, profileId: String?, patch: MobilePrintSettingsPatch)] {
        lock.withLock { $0.savedDefaults }
    }

    var markedPrepCalls: [(weekStartDate: String, assetIds: [String])] {
        lock.withLock { $0.markedPrepCalls }
    }

    func listProvisionedPrinters() async throws -> [ProvisionedPrinter] {
        lock.withLock { $0.printers }
    }

    func listPrintProfiles() async throws -> [MobilePrintProfile] {
        lock.withLock { $0.profiles }
    }

    func resolveBatch(target: MobilePrintBatchTarget) async throws -> MobileResolvedPrintBatch {
        _ = target
        return lock.withLock { $0.batch }
    }

    func queryPrinterStatus(printerId: String) async -> MobilePrinterStatus {
        lock.withLock {
            $0.statusByPrinterId[printerId]
                ?? MobilePrinterStatus(printerId: printerId, state: .idle, reachable: true, acceptingJobs: true)
        }
    }

    func cachedOfficePdfURL(assetId: String) async -> URL? {
        lock.withLock { $0.cachedOfficeURLs[assetId] }
    }

    func preparePdfForItem(_ item: MobilePrintBatchItem) async throws -> MobilePrintSourceDocument {
        switch item.kind {
        case .office:
            if let cached = lock.withLock({ $0.cachedOfficeURLs[item.assetId] }) {
                return MobilePrintSourceDocument(url: cached, format: .pdf)
            }
            throw MobilePrintError.officePdfNotCached(item.title)
        case .pdf:
            guard let path = item.localFilePath else {
                throw MobilePrintError.fileMissing(item.title)
            }
            return MobilePrintSourceDocument(url: URL(fileURLWithPath: path), format: .pdf)
        case .image:
            guard let path = item.localFilePath else {
                throw MobilePrintError.fileMissing(item.title)
            }
            return MobilePrintSourceDocument(url: URL(fileURLWithPath: path), format: .image)
        }
    }

    func submitPreparedJob(
        _ job: MobilePreparedPrintJob,
        printerId: String,
        cancellation: CubbySyncCancellation
    ) async throws -> MobilePrintSubmissionOutcome {
        _ = printerId
        if cancellation.isCancelled {
            throw MobilePrintError.cancelled
        }
        let shouldFail = lock.withLock { $0.failSubmissionForItemIds.contains(job.itemId) }
        if shouldFail {
            throw MobilePrintError.submissionFailed("TCP 9100 connection reset during \(job.title)")
        }
        lock.withLock { $0.submittedJobs.append(job) }
        return MobilePrintSubmissionOutcome(
            itemId: job.itemId,
            jobReference: "job-\(job.itemId)",
            bytesSent: job.pdfData.count
        )
    }

    func saveAssetPrintDefaults(
        assetId: String,
        profileId: String?,
        overrides: MobilePrintSettingsPatch
    ) async throws {
        lock.withLock {
            $0.savedDefaults.append((assetId: assetId, profileId: profileId, patch: overrides))
        }
    }

    func markPrintPrepStepsComplete(weekStartDate: String, assetIds: [String]) async throws -> Int {
        lock.withLock {
            $0.markedPrepCalls.append((weekStartDate: weekStartDate, assetIds: assetIds))
        }
        return assetIds.count
    }
}

// MARK: - PDF & Image Fixture Generators

private func writeSamplePDF(
    to url: URL,
    pageCount: Int,
    pageSize: CGSize = CGSize(width: MobilePrintPaperSize.a4.widthPoints, height: MobilePrintPaperSize.a4.heightPoints)
) throws {
    var mediaBox = CGRect(origin: .zero, size: pageSize)
    guard let context = CGContext(url as CFURL, mediaBox: &mediaBox, nil) else {
        throw MobilePrintError.invalidDocument("Failed to create test PDF context")
    }
    for idx in 0 ..< pageCount {
        context.beginPDFPage(nil)
        context.setFillColor(CGColor(red: 0.95, green: 0.95 - CGFloat(idx) * 0.05, blue: 0.95, alpha: 1))
        context.fill(mediaBox)
        context.endPDFPage()
    }
    context.closePDF()
}

private func writeSamplePNG(to url: URL, width: Int = 300, height: Int = 200) throws {
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    guard let context = CGContext(
        data: nil,
        width: width,
        height: height,
        bitsPerComponent: 8,
        bytesPerRow: width * 4,
        space: colorSpace,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else {
        throw MobilePrintError.invalidDocument("Failed to create bitmap context")
    }
    context.setFillColor(CGColor(red: 0.06, green: 0.72, blue: 0.50, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    guard let image = context.makeImage(),
          let destination = CGImageDestinationCreateWithURL(
              url as CFURL,
              UTType.png.identifier as CFString,
              1,
              nil
          )
    else {
        throw MobilePrintError.invalidDocument("Failed to create PNG image destination")
    }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else {
        throw MobilePrintError.invalidDocument("Failed to write PNG fixture")
    }
}

private func makeDefaultPrinter(
    id: String = "school-c458",
    authStatus: PrinterAuthStatus = .ready,
    maxCopiesPerItem: Int = 100,
    maxTotalSheetsPerBatch: Int = 500
) -> ProvisionedPrinter {
    ProvisionedPrinter(
        id: id,
        name: "KONICA MINOLTA bizhub C458",
        host: "192.168.48.255",
        isDefault: true,
        authStatus: authStatus,
        supportsIppStatus: true,
        maxCopiesPerItem: maxCopiesPerItem,
        maxTotalSheetsPerBatch: maxTotalSheetsPerBatch
    )
}

// MARK: - PrintBatchStore & MobilePdfPrintPreparer Suites

@Suite("PrintBatchStore & MobilePdfPrintPreparer")
struct PrintBatchStoreTests {

    @Test("Hard blocks (missing auth, safety cap, invalid page range) can NEVER be overridden")
    func hardBlocksCannotBeOverridden() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-hardblocks")
        defer { tempDir.cleanup() }

        let pdfURL = tempDir.url.appendingPathComponent("worksheet.pdf")
        try writeSamplePDF(to: pdfURL, pageCount: 4)

        let item = MobilePrintBatchItem(
            assetId: "asset-1",
            title: "Weather Worksheet",
            kind: .pdf,
            filename: "worksheet.pdf",
            localFilePath: pdfURL.path,
            slotLabels: ["Circle Time"],
            settings: MobilePrintSettings(paperSize: .a4, copies: 10, duplexMode: .oneSided)
        )
        let batch = MobileResolvedPrintBatch(
            target: .timetableDay(isoDate: "2026-12-15"),
            title: "Print Tuesday",
            weekStartDate: "2026-12-14",
            items: [item]
        )

        // 1. Missing auth preset -> hard blocked even if overrideIppPreflight = true
        let unauthPort = FakeMobilePrintPort(
            printers: [makeDefaultPrinter(authStatus: .missingPreset)],
            batch: batch
        )
        let unauthStore = PrintBatchStore(
            target: batch.target,
            port: unauthPort,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await unauthStore.load()
        unauthStore.overrideIppPreflight = true

        #expect(unauthStore.hardBlocks.contains(where: { $0.id == "auth-missing" }))
        #expect(!unauthStore.canSubmit)
        await unauthStore.requestSubmit()
        #expect(unauthPort.submittedJobs.isEmpty)

        // 2. Ready auth, but safety cap exceeded & invalid page range -> hard blocked even with override
        let cappedPrinter = makeDefaultPrinter(
            authStatus: .ready,
            maxCopiesPerItem: 5,
            maxTotalSheetsPerBatch: 12
        )
        let cappedPort = FakeMobilePrintPort(printers: [cappedPrinter], batch: batch)
        let cappedStore = PrintBatchStore(
            target: batch.target,
            port: cappedPort,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await cappedStore.load()
        cappedStore.overrideIppPreflight = true

        // 10 copies > maxCopiesPerItem (5), 40 sheets > maxTotalSheetsPerBatch (12)
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "copies-cap-asset-1" }))
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "sheets-cap" }))
        #expect(!cappedStore.canSubmit)

        // Lower copies within cap, then enter invalid page range -> still hard blocked
        cappedStore.updateSettings(for: "asset-1") {
            $0.copies = 2
            $0.pageRange = "5-2"
        }
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "range-asset-1" }))
        #expect(!cappedStore.canSubmit)

        // Out-of-bounds page range on 4-page PDF -> still hard blocked
        cappedStore.updateSettings(for: "asset-1") {
            $0.pageRange = "1-6"
        }
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "range-asset-1" }))
        #expect(!cappedStore.canSubmit)

        // Valid range within caps -> submittable
        cappedStore.updateSettings(for: "asset-1") {
            $0.pageRange = "1-3"
        }
        #expect(cappedStore.hardBlocks.isEmpty)
        #expect(cappedStore.canSubmit)
    }

    @Test("Non-blocking IPP warnings keep Print enabled while transient IPP blocks require explicit override")
    func warningsVsTransientIppOverride() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-ipp")
        defer { tempDir.cleanup() }

        let pdfURL = tempDir.url.appendingPathComponent("poster.pdf")
        try writeSamplePDF(to: pdfURL, pageCount: 1)

        let item = MobilePrintBatchItem(
            assetId: "asset-poster",
            title: "Seasons Poster",
            kind: .pdf,
            filename: "poster.pdf",
            localFilePath: pdfURL.path,
            settings: MobilePrintSettings(paperSize: .a3, copies: 1, colorMode: .color)
        )
        let batch = MobileResolvedPrintBatch(
            target: .asset(assetId: "asset-poster"),
            title: "Print Asset",
            items: [item]
        )

        let printer = makeDefaultPrinter()
        let warningStatus = MobilePrinterStatus(
            printerId: printer.id,
            state: .idle,
            reachable: true,
            acceptingJobs: true,
            warnings: ["Low Paper Tray 1", "Toner Filter Full"]
        )
        let port = FakeMobilePrintPort(
            printers: [printer],
            batch: batch,
            statusByPrinterId: [printer.id: warningStatus]
        )
        let store = PrintBatchStore(
            target: batch.target,
            port: port,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.nonBlockingWarnings == ["Low Paper Tray 1", "Toner Filter Full"])
        #expect(store.transientIppBlocks.isEmpty)
        #expect(store.canSubmit)

        // Now copier goes offline / unreachable -> blocked by default
        port.setStatus(
            .unreachable(printerId: printer.id, message: "Copier unreachable — join school Wi-Fi."),
            for: printer.id
        )
        await store.refreshPrinterStatus()

        #expect(!store.transientIppBlocks.isEmpty)
        #expect(store.hardBlocks.isEmpty)
        #expect(!store.canSubmit)

        // Explicit IPP override unlocks submission
        store.overrideIppPreflight = true
        #expect(store.canSubmit)

        await store.requestSubmit()
        #expect(port.submittedJobs.count == 1)
        #expect(store.state == .completed(sentCount: 1, prepMarkedCount: 0))
    }

    @Test("Large-batch 50-sheet two-tap confirmation guard prevents accidental single-tap print")
    func largeBatchTwoTapGuard() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-large")
        defer { tempDir.cleanup() }

        let pdfURL = tempDir.url.appendingPathComponent("packet.pdf")
        try writeSamplePDF(to: pdfURL, pageCount: 4) // 2 sheets duplex * 25 copies = 50 sheets

        let item = MobilePrintBatchItem(
            assetId: "asset-packet",
            title: "Phonics Packet",
            kind: .pdf,
            filename: "packet.pdf",
            localFilePath: pdfURL.path,
            settings: MobilePrintSettings(copies: 25, duplexMode: .twoSidedLongEdge)
        )
        let batch = MobileResolvedPrintBatch(
            target: .asset(assetId: "asset-packet"),
            title: "Print Asset",
            items: [item]
        )

        let port = FakeMobilePrintPort(printers: [makeDefaultPrinter()], batch: batch)
        let store = PrintBatchStore(
            target: batch.target,
            port: port,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.totalEstimatedSheets == 50)
        #expect(store.requiresLargeBatchConfirmation)
        #expect(!store.awaitingLargeBatchConfirmation)

        // First tap arms confirmation without submitting
        await store.requestSubmit()
        #expect(store.awaitingLargeBatchConfirmation)
        #expect(port.submittedJobs.isEmpty)

        // Editing copies resets the armed confirmation
        store.updateSettings(for: "asset-packet") { $0.copies = 26 }
        #expect(!store.awaitingLargeBatchConfirmation)

        // Re-arm and confirm on second tap
        await store.requestSubmit()
        #expect(store.awaitingLargeBatchConfirmation)
        await store.requestSubmit()

        #expect(!store.awaitingLargeBatchConfirmation)
        #expect(port.submittedJobs.count == 1)
        #expect(store.state == .completed(sentCount: 1, prepMarkedCount: 0))
    }

    @Test("Halt-on-first-error + Retry Remaining never duplicates already-succeeded jobs and marks weekly print Prep Steps")
    func haltOnErrorAndRetryRemaining() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-retry")
        defer { tempDir.cleanup() }

        let pdf1 = tempDir.url.appendingPathComponent("a.pdf")
        let pdf2 = tempDir.url.appendingPathComponent("b.pdf")
        let pdf3 = tempDir.url.appendingPathComponent("c.pdf")
        try writeSamplePDF(to: pdf1, pageCount: 1)
        try writeSamplePDF(to: pdf2, pageCount: 2)
        try writeSamplePDF(to: pdf3, pageCount: 1)

        let items = [
            MobilePrintBatchItem(assetId: "a1", title: "Sheet A", kind: .pdf, localFilePath: pdf1.path),
            MobilePrintBatchItem(assetId: "a2", title: "Sheet B", kind: .pdf, localFilePath: pdf2.path),
            MobilePrintBatchItem(assetId: "a3", title: "Sheet C", kind: .pdf, localFilePath: pdf3.path),
        ]
        let batch = MobileResolvedPrintBatch(
            target: .timetableDay(isoDate: "2026-12-15"),
            title: "Print Tuesday",
            weekStartDate: "2026-12-14",
            items: items
        )

        let port = FakeMobilePrintPort(
            printers: [makeDefaultPrinter()],
            batch: batch,
            failSubmissionForItemIds: ["a2"]
        )
        var mutationNotifications = 0
        let store = PrintBatchStore(
            target: batch.target,
            port: port,
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            onVaultDidMutate: { mutationNotifications += 1 }
        )
        await store.load()

        // First attempt: a1 succeeds, a2 fails, a3 is never sent
        await store.requestSubmit()

        #expect(port.submittedJobs.map(\.assetId) == ["a1"])
        if case .halted(let sentCount, let failedItemId, let remainingCount, _) = store.state {
            #expect(sentCount == 1)
            #expect(failedItemId == "a2")
            #expect(remainingCount == 2)
        } else {
            Issue.record("Expected halted state, got \(store.state)")
        }
        #expect(store.rows[0].isSucceeded)
        if case .failed = store.rows[1].submissionStatus {} else {
            Issue.record("Expected row 1 failed")
        }
        #expect(store.rows[2].submissionStatus == .unsent)

        // Network recovers -> Retry Remaining sends ONLY a2 and a3 (never duplicates a1!)
        port.setFailSubmission(for: [])
        await store.retryRemaining()

        #expect(port.submittedJobs.map(\.assetId) == ["a1", "a2", "a3"])
        #expect(store.state == .completed(sentCount: 3, prepMarkedCount: 2))
        #expect(port.markedPrepCalls.count == 2)
        #expect(port.markedPrepCalls[0].weekStartDate == "2026-12-14")
        #expect(port.markedPrepCalls[0].assetIds == ["a1"])
        #expect(port.markedPrepCalls[1].assetIds == ["a2", "a3"])
        #expect(mutationNotifications >= 2)
    }

    @Test("Save as Default persists sparse diff + Print Profile back to Vault and resets modified flag")
    func saveAsDefaultPersistsDiff() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-save-default")
        defer { tempDir.cleanup() }

        let pdfURL = tempDir.url.appendingPathComponent("craft.pdf")
        try writeSamplePDF(to: pdfURL, pageCount: 2)

        let worksheetProfile = MobilePrintProfile(
            id: "prof-worksheet",
            name: "Class Worksheet",
            settings: MobilePrintSettings(
                paperSize: .a4,
                paperSource: .auto,
                copies: 20,
                colorMode: .grayscale,
                duplexMode: .twoSidedLongEdge
            )
        )
        let item = MobilePrintBatchItem(
            assetId: "asset-craft",
            title: "Leaf Craft",
            kind: .pdf,
            localFilePath: pdfURL.path,
            profileId: nil,
            settings: .default
        )
        let batch = MobileResolvedPrintBatch(
            target: .asset(assetId: "asset-craft"),
            title: "Print Asset",
            items: [item]
        )

        let port = FakeMobilePrintPort(
            printers: [makeDefaultPrinter()],
            profiles: [worksheetProfile],
            batch: batch
        )
        var didMutate = false
        let store = PrintBatchStore(
            target: batch.target,
            port: port,
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            onVaultDidMutate: { didMutate = true }
        )
        await store.load()

        #expect(!store.rows[0].isModifiedFromBaseline)

        // Apply Print Profile and override paperSource to Bypass Tray
        store.applyProfile("prof-worksheet", to: "asset-craft")
        store.updateSettings(for: "asset-craft") { $0.paperSource = .bypassTray }
        #expect(store.rows[0].isModifiedFromBaseline)

        await store.saveRowAsDefault(rowId: "asset-craft")

        #expect(!store.rows[0].isModifiedFromBaseline)
        #expect(store.rows[0].saveDefaultFeedback == "Saved as default")
        #expect(didMutate)
        #expect(port.savedDefaults.count == 1)
        #expect(port.savedDefaults[0].assetId == "asset-craft")
        #expect(port.savedDefaults[0].profileId == "prof-worksheet")
        #expect(port.savedDefaults[0].patch == MobilePrintSettingsPatch(paperSource: .bypassTray))
    }

    @Test("Uncached Office Assets move into Skipped while cached Office Assets stay printable")
    func officeAssetCachingClassification() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-office")
        defer { tempDir.cleanup() }

        let cachedPdf = tempDir.url.appendingPathComponent("cached-slides.pdf")
        try writeSamplePDF(to: cachedPdf, pageCount: 3)

        let cachedOffice = MobilePrintBatchItem(
            assetId: "office-cached",
            title: "Morning Slides.pptx",
            kind: .office,
            filename: "Morning Slides.pptx",
            localFilePath: nil
        )
        let uncachedOffice = MobilePrintBatchItem(
            assetId: "office-uncached",
            title: "Next Month Plan.docx",
            kind: .office,
            filename: "Next Month Plan.docx",
            localFilePath: "/vault/assets/next-month.docx"
        )
        let batch = MobileResolvedPrintBatch(
            target: .timetableDay(isoDate: "2026-12-15"),
            title: "Print Tuesday",
            items: [cachedOffice, uncachedOffice]
        )

        let port = FakeMobilePrintPort(
            printers: [makeDefaultPrinter()],
            batch: batch,
            cachedOfficeURLs: ["office-cached": cachedPdf]
        )
        let store = PrintBatchStore(
            target: batch.target,
            port: port,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.rows.map(\.id) == ["office-cached"])
        #expect(store.rows[0].pageCount == 3)
        #expect(store.skipped.count == 1)
        #expect(store.skipped[0].assetId == "office-uncached")
        #expect(store.skipped[0].reason == MobileSkippedPrintItem.officeNotCachedReason)
    }

    @Test("MobilePdfPrintPreparer slices PDF page ranges, rescales A4 to A3, and wraps PNG images into A4/A3 PDFs")
    func pdfSlicingRescalingAndImageWrapping() throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-pdfkit")
        defer { tempDir.cleanup() }

        // Page range parser checks
        #expect(try MobilePdfPrintPreparer.parsePageRange("1-3, 5, 2-4", pageCount: 10) == [1, 2, 3, 4, 5])
        #expect(try MobilePdfPrintPreparer.parsePageRange("  ", pageCount: 5) == nil)
        #expect(throws: MobilePageRangeError.nonPositivePage(0)) {
            _ = try MobilePdfPrintPreparer.parsePageRange("0-2", pageCount: 5)
        }
        #expect(throws: MobilePageRangeError.invertedRange(start: 4, end: 2)) {
            _ = try MobilePdfPrintPreparer.parsePageRange("4-2", pageCount: 5)
        }
        #expect(throws: MobilePageRangeError.emptyToken) {
            _ = try MobilePdfPrintPreparer.parsePageRange("1,,3", pageCount: 5)
        }
        #expect(throws: MobilePageRangeError.outOfBounds(page: 6, pageCount: 5)) {
            _ = try MobilePdfPrintPreparer.parsePageRange("1-6", pageCount: 5)
        }

        // Sheet count estimation (3 selected pages duplex = ceil(3/2) = 2 sheets * 10 copies = 20 sheets)
        let duplexSettings = MobilePrintSettings(
            paperSize: .a3,
            copies: 10,
            duplexMode: .twoSidedLongEdge,
            pageRange: "2-3, 5",
            scalingMode: .fitToPage
        )
        #expect(MobilePdfPrintPreparer.estimatedSheetCount(pageCount: 5, settings: duplexSettings) == 20)

        // Real 5-page A4 PDF -> slice "2-3, 5" + rescale to A3
        let pdfURL = tempDir.url.appendingPathComponent("five-pages.pdf")
        try writeSamplePDF(to: pdfURL, pageCount: 5)

        let preparedPdf = try MobilePdfPrintPreparer.prepareJob(
            source: MobilePrintSourceDocument(url: pdfURL, format: .pdf),
            settings: duplexSettings,
            itemId: "pdf-1",
            assetId: "pdf-1",
            title: "Five Page Workbook"
        )
        #expect(preparedPdf.pageCount == 3)
        #expect(preparedPdf.sheetCount == 20)
        #expect(preparedPdf.settings.pageRange == nil)

        let slicedDoc = try #require(PDFDocument(data: preparedPdf.pdfData))
        #expect(slicedDoc.pageCount == 3)
        let firstPageBounds = try #require(slicedDoc.page(at: 0)?.bounds(for: .mediaBox))
        #expect(abs(firstPageBounds.width - MobilePrintPaperSize.a3.widthPoints) < 2.0)
        #expect(abs(firstPageBounds.height - MobilePrintPaperSize.a3.heightPoints) < 2.0)

        // Real PNG image (landscape 300x200) -> wrap into A4 landscape PDF
        let pngURL = tempDir.url.appendingPathComponent("flashcard.png")
        try writeSamplePNG(to: pngURL, width: 300, height: 200)

        let preparedImg = try MobilePdfPrintPreparer.prepareJob(
            source: MobilePrintSourceDocument(url: pngURL, format: .image),
            settings: MobilePrintSettings(paperSize: .a4, copies: 2, scalingMode: .fitToPage),
            itemId: "img-1",
            assetId: "img-1",
            title: "Flashcard Photo"
        )
        #expect(preparedImg.pageCount == 1)
        #expect(preparedImg.sheetCount == 2)
        let imgDoc = try #require(PDFDocument(data: preparedImg.pdfData))
        #expect(imgDoc.pageCount == 1)
        let imgPageBounds = try #require(imgDoc.page(at: 0)?.bounds(for: .mediaBox))
        #expect(abs(imgPageBounds.width - MobilePrintPaperSize.a4.heightPoints) < 2.0)
        #expect(abs(imgPageBounds.height - MobilePrintPaperSize.a4.widthPoints) < 2.0)
    }

    @Test("Gemini submit_print_batch is ALWAYS confirmation-gated and populates preview from prior plan_token response")
    func geminiPrintConfirmationGating() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-gemini")
        defer { tempDir.cleanup() }
        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        let descriptor = GeminiMCPToolDescriptor(
            name: "submit_print_batch",
            description: "Submit a planned print batch to the school copier.",
            parametersJSON: #"{"type":"object"}"#,
            readOnlyHint: false,
            destructiveHint: false,
            isNativeTool: false
        )
        let catalog = GeminiMCPCatalog(descriptors: [descriptor])
        let call = GeminiFunctionCall(
            id: "call-1",
            name: "submit_print_batch",
            argumentsJSON: #"{"plan_token":"tok-tuesday-42","force":false}"#
        )

        let decision = GeminiMCPHost.evaluateSafety(for: call, in: catalog)
        if case .requiresConfirmation(let matched) = decision {
            #expect(matched.name == "submit_print_batch")
        } else {
            Issue.record("Expected submit_print_batch to require explicit confirmation")
        }

        let planResponseJSON = """
        {
          "plan_token": "tok-tuesday-42",
          "printer_name": "KONICA MINOLTA bizhub C458",
          "total_sheets": 21,
          "warnings": ["Low Paper Tray 1"],
          "items": [
            {
              "asset_id": "a1",
              "title": "Weather Tracing",
              "profile_name": "Class Worksheet",
              "settings": {
                "copies": 20,
                "paper_size": "a4",
                "color_mode": "grayscale",
                "duplex_mode": "twoSidedLongEdge"
              }
            },
            {
              "asset_id": "a2",
              "title": "Rainbow Poster",
              "settings": {
                "copies": 1,
                "paper_size": "a3",
                "paper_source": "bypassTray",
                "color_mode": "color",
                "duplex_mode": "oneSided"
              }
            }
          ]
        }
        """

        let loopContents: [GeminiContentTurn] = [
            GeminiContentTurn(
                role: .user,
                parts: [
                    .functionResponse(
                        GeminiFunctionResponse(
                            id: "plan-call-1",
                            name: "plan_timetable_day_print",
                            responseJSON: planResponseJSON
                        )
                    )
                ]
            )
        ]

        let pending = await GeminiMCPHost.buildPendingToolCall(
            call: call,
            descriptor: descriptor,
            client: client,
            loopContents: loopContents
        )

        let preview = try #require(pending.printPreview)
        #expect(pending.actionTitle == "Send to School Copier?")
        #expect(preview.printerName == "KONICA MINOLTA bizhub C458")
        #expect(preview.totalSheets == 21)
        #expect(preview.warnings == ["Low Paper Tray 1"])
        #expect(preview.items.count == 2)
        #expect(preview.items[0].title == "Weather Tracing")
        #expect(preview.items[0].recipe == "Class Worksheet · 20× · A4 · Gray · 2-sided")
        #expect(preview.items[1].title == "Rainbow Poster")
        #expect(preview.items[1].recipe == "1× · A3 · Bypass · Color · 1-sided")
    }

    @Test("Unsaved local preview PDF prints through preflight and confirmation without creating an Asset or altering Vault/Prep state")
    func unsavedLocalPreviewPdfDirectPrint() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-local-preview")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        // Place an unsaved preview PDF inside private app storage (outside Vault Assets).
        let previewsDir = tempDir.url
            .appendingPathComponent("CubbyLocal", isDirectory: true)
            .appendingPathComponent("GeminiPreviews", isDirectory: true)
            .appendingPathComponent("thread-1", isDirectory: true)
        try FileManager.default.createDirectory(at: previewsDir, withIntermediateDirectories: true)
        let previewPDF = previewsDir.appendingPathComponent("worksheet-v2.pdf")
        try writeSamplePDF(to: previewPDF, pageCount: 2)

        let printer = ProvisionedPrinter(
            id: "c458",
            name: "KONICA MINOLTA bizhub C458",
            host: "10.0.0.50",
            isDefault: true,
            authStatus: .ready,
            supportsIppStatus: true,
            maxCopiesPerItem: 60,
            maxTotalSheetsPerBatch: 200
        )

        let target = MobilePrintBatchTarget.localPdf(
            filePath: previewPDF.path,
            title: "Colour Patterns Worksheet V2"
        )
        let previewItem = MobilePrintBatchItem(
            assetId: "local-preview:worksheet-v2.pdf",
            title: "Colour Patterns Worksheet V2",
            kind: .pdf,
            filename: "worksheet-v2.pdf",
            localFilePath: previewPDF.path,
            slotLabels: [],
            profileId: nil,
            profileName: nil,
            settings: .default,
            alreadyReadyReason: nil,
            isUnsavedLocalFile: true
        )
        let batch = MobileResolvedPrintBatch(
            target: target,
            title: "Colour Patterns Worksheet V2",
            weekStartDate: nil,
            items: [previewItem],
            skipped: []
        )

        let port = FakeMobilePrintPort(
            printers: [printer],
            batch: batch,
            statusByPrinterId: [
                "c458": MobilePrinterStatus(
                    printerId: "c458",
                    state: .stopped,
                    reachable: true,
                    acceptingJobs: false,
                    blockingErrors: ["Copier is stopped."]
                )
            ]
        )

        let store = PrintBatchStore(target: target, port: port)
        await store.load()

        #expect(store.rows.count == 1)
        #expect(store.rows[0].item.isUnsavedLocalFile)
        #expect(store.rows[0].pageCount == 2)
        #expect(store.weekStartDate == nil)

        // 1. Preflight failure blocks submission until copier recovers or override is toggled.
        #expect(store.isBlockedByTransientIpp)
        #expect(!store.canSubmit)

        // 2. Saving as default is a no-op for unsaved local preview PDFs.
        store.updateSettings(for: store.rows[0].id) { $0.copies = 30 }
        await store.saveRowAsDefault(rowId: store.rows[0].id)
        #expect(port.savedDefaults.isEmpty)

        // 3. Recover copier -> large batch (30 copies * 2 pages = 60 sheets >= 50) requires confirmation.
        port.setStatus(
            MobilePrinterStatus(printerId: "c458", state: .idle, reachable: true, acceptingJobs: true),
            for: "c458"
        )
        await store.refreshPrinterStatus()
        #expect(store.canSubmit)
        #expect(store.requiresLargeBatchConfirmation)

        await store.requestSubmit()
        #expect(store.awaitingLargeBatchConfirmation)
        #expect(port.submittedJobs.isEmpty)

        // Cancel large-batch confirmation -> still nothing submitted.
        store.cancelLargeBatchConfirmation()
        #expect(!store.awaitingLargeBatchConfirmation)
        #expect(port.submittedJobs.isEmpty)

        // Confirm and submit -> sends prepared PDF bytes without touching Vault or Prep Checklist.
        await store.requestSubmit()
        await store.requestSubmit()
        #expect(port.submittedJobs.count == 1)
        #expect(!port.submittedJobs[0].pdfData.isEmpty)
        #expect(port.submittedJobs[0].title == "Colour Patterns Worksheet V2")
        #expect(port.markedPrepCalls.isEmpty)

        let libraryAfter = try await client.library()
        #expect(libraryAfter.assets.isEmpty)

        // 4. RustMobilePrintPort confines .localPdf strictly to GeminiPreviews/ + .pdf extension.
        let printerStore = ProvisionedPrinterStore(
            storage: storage,
            keychainStore: StubOperateKeychainStore()
        )
        let officeCache = OfficePdfCacheStore(storage: storage)
        let previewsRoot = storage.localStateDirectoryURL
            .appendingPathComponent("GeminiPreviews", isDirectory: true)
        let rustPort = RustMobilePrintPort(
            client: client,
            printerStore: printerStore,
            officePdfCache: officeCache,
            allowedLocalPdfRootURL: previewsRoot
        )

        let resolvedLocal = try await rustPort.resolveBatch(target: target)
        #expect(resolvedLocal.weekStartDate == nil)
        #expect(resolvedLocal.items.count == 1)
        #expect(resolvedLocal.items[0].isUnsavedLocalFile)

        // Reject files in CubbyLocal/ outside GeminiPreviews/ (e.g. gemini_chat.sqlite).
        let sqliteURL = storage.localStateDirectoryURL.appendingPathComponent("gemini_chat.sqlite")
        try Data("sqlite".utf8).write(to: sqliteURL)
        let sqliteTarget = MobilePrintBatchTarget.localPdf(
            filePath: sqliteURL.path,
            title: "Database"
        )
        await #expect(throws: MobilePrintError.self) {
            _ = try await rustPort.resolveBatch(target: sqliteTarget)
        }

        // Reject non-PDF files even inside GeminiPreviews/.
        let txtURL = previewsDir.appendingPathComponent("notes.txt")
        try Data("plain text".utf8).write(to: txtURL)
        let txtTarget = MobilePrintBatchTarget.localPdf(
            filePath: txtURL.path,
            title: "Text"
        )
        await #expect(throws: MobilePrintError.self) {
            _ = try await rustPort.resolveBatch(target: txtTarget)
        }

        // Reject files outside private app storage altogether.
        let outsideURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-outside-\(UUID().uuidString).pdf")
        try writeSamplePDF(to: outsideURL, pageCount: 1)
        defer { try? FileManager.default.removeItem(at: outsideURL) }

        let outsideTarget = MobilePrintBatchTarget.localPdf(
            filePath: outsideURL.path,
            title: "Outside"
        )
        await #expect(throws: MobilePrintError.self) {
            _ = try await rustPort.resolveBatch(target: outsideTarget)
        }
    }
}
