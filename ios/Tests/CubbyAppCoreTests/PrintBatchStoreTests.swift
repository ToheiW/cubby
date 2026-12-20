import CoreGraphics
import CryptoKit
import CubbyAppCore
import CubbyClient
import CubbyGemini
import CubbySync
import Foundation
import ImageIO
import os
import PDFKit
import SQLite3
import Testing
import UniformTypeIdentifiers

// MARK: - Thin 2-Method DirectPrinterTransport Test Double (Copier Network I/O Only)

private nonisolated final class ScriptedDirectPrinterTransport: DirectPrinterTransport, Sendable {
    struct SubmittedJob: Sendable {
        let printer: FfiProvisionedPrinter
        let jobName: String
        let settings: FfiPrintSettings
        let pdfBytes: Data
    }

    private struct State: Sendable {
        var statusByPrinterId: [String: FfiPrinterStatus] = [:]
        var failJobNames: Set<String> = []
        var submittedJobs: [SubmittedJob] = []
    }

    private let lock: OSAllocatedUnfairLock<State>

    init(
        statusByPrinterId: [String: FfiPrinterStatus] = [:],
        failJobNames: Set<String> = []
    ) {
        self.lock = OSAllocatedUnfairLock(
            initialState: State(
                statusByPrinterId: statusByPrinterId,
                failJobNames: failJobNames
            )
        )
    }

    func setStatus(_ status: FfiPrinterStatus, for printerId: String) {
        lock.withLock { $0.statusByPrinterId[printerId] = status }
    }

    func setFailJobNames(_ names: Set<String>) {
        lock.withLock { $0.failJobNames = names }
    }

    var submittedJobs: [SubmittedJob] {
        lock.withLock { $0.submittedJobs }
    }

    func queryStatus(
        printer: FfiProvisionedPrinter,
        timeoutMs: UInt32?
    ) async throws -> FfiPrinterStatus {
        _ = timeoutMs
        return lock.withLock {
            $0.statusByPrinterId[printer.id]
                ?? FfiPrinterStatus(printerId: printer.id, reachable: true, state: .idle, acceptingJobs: true)
        }
    }

    func submitJob(
        printer: FfiProvisionedPrinter,
        jobName: String,
        settings: FfiPrintSettings,
        pdfBytes: Data,
        timeoutMs: UInt32?
    ) async throws -> FfiDirectJobSubmission {
        _ = timeoutMs
        let shouldFail = lock.withLock { $0.failJobNames.contains(jobName) }
        if shouldFail {
            throw MobilePrintError.submissionFailed("TCP 9100 connection reset during \(jobName)")
        }
        lock.withLock {
            $0.submittedJobs.append(
                SubmittedJob(
                    printer: printer,
                    jobName: jobName,
                    settings: settings,
                    pdfBytes: pdfBytes
                )
            )
        }
        return FfiDirectJobSubmission(bytesSent: UInt64(pdfBytes.count))
    }
}

// MARK: - Real Vault & Fixture Helpers

private func makeSamplePDFData(
    pageCount: Int,
    pageSize: CGSize = CGSize(width: FfiPrintPaperSize.a4.widthPoints, height: FfiPrintPaperSize.a4.heightPoints)
) throws -> Data {
    let data = NSMutableData()
    guard let consumer = CGDataConsumer(data: data as CFMutableData) else {
        throw MobilePrintError.invalidDocument("Failed to allocate test PDF buffer")
    }
    var mediaBox = CGRect(origin: .zero, size: pageSize)
    guard let context = CGContext(consumer: consumer, mediaBox: &mediaBox, nil) else {
        throw MobilePrintError.invalidDocument("Failed to create test PDF context")
    }
    for idx in 0 ..< pageCount {
        context.beginPDFPage(nil)
        context.setFillColor(CGColor(red: 0.95, green: 0.95 - CGFloat(idx) * 0.05, blue: 0.95, alpha: 1))
        context.fill(mediaBox)
        context.endPDFPage()
    }
    context.closePDF()
    return data as Data
}

private func writeSamplePDF(
    to url: URL,
    pageCount: Int,
    pageSize: CGSize = CGSize(width: FfiPrintPaperSize.a4.widthPoints, height: FfiPrintPaperSize.a4.heightPoints)
) throws {
    try makeSamplePDFData(pageCount: pageCount, pageSize: pageSize).write(to: url, options: [.atomic])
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

private func makeProvisionedFfiPrinter(
    id: String = "school-c458",
    authStatus: FfiPrinterAuthStatus = .ready,
    maxCopiesPerItem: UInt16 = 100,
    maxTotalSheetsPerBatch: UInt32 = 500,
    pjlAuthLines: [String]? = nil
) -> FfiProvisionedPrinter {
    let resolvedAuthLines = pjlAuthLines ?? (
        authStatus == .ready
            ? ["@PJL SET KMUSERNAME=\"teacher\"", "@PJL SET KMUSERKEY2=\"OPAQUE_ENCRYPTED_TOKEN\""]
            : []
    )
    return FfiProvisionedPrinter(
        id: id,
        name: "KONICA MINOLTA bizhub C458",
        host: "192.168.48.255",
        rawPort: 9100,
        ippUri: "http://192.168.48.255:631/ipp",
        driverDialect: .konicaMinoltaC458,
        isDefault: true,
        maxCopiesPerItem: maxCopiesPerItem,
        maxTotalSheetsPerBatch: maxTotalSheetsPerBatch,
        authStatus: authStatus,
        authSummary: authStatus == .ready ? "User Auth ready" : "Auth Missing",
        pjlAuthLines: resolvedAuthLines
    )
}

private func seedRealPdfAsset(
    client: CubbyClient,
    filename: String,
    title: String,
    pageCount: Int
) async throws -> MobileAssetSummary {
    let pdfBytes = try makeSamplePDFData(pageCount: pageCount)
    return try await client.saveGeneratedPdfAsset(
        SaveGeneratedPdfAssetInput(
            filename: filename,
            pdfBytes: pdfBytes,
            title: title,
            notesMarkdown: "",
            themeIds: [],
            tagNames: [],
            lessonId: nil,
            groupId: nil
        )
    )
}

private func seedRealOfficeAsset(
    client: CubbyClient,
    tempDir: URL,
    filename: String,
    title: String,
    contents: Data
) async throws -> MobileAssetSummary {
    let staged = tempDir.appendingPathComponent("\(UUID().uuidString)-\(filename)")
    try contents.write(to: staged, options: [.atomic])
    let inboxItem = try await client.ingestStagedInboxFile(
        stagedPath: staged.path,
        suggestedFilename: filename
    )
    let filed = try await client.fileInboxItems(
        MobileFileInboxInput(
            relativePaths: [inboxItem.relativePath],
            title: title,
            notesMarkdown: "",
            themeIds: [],
            tagNames: [],
            lessonId: nil,
            groupId: nil,
            createGroupTitle: nil,
            allowUnassigned: true
        )
    )
    return try #require(filed.first)
}

private func scheduleAssetsOnTimetableDay(
    client: CubbyClient,
    weekDate: String,
    weekday: String,
    assetIds: [String]
) async throws {
    try await callRealMCPTool(
        client: client,
        name: "manage_timetable_week",
        argumentsJSON: """
        {
          "week_date": "\(weekDate)",
          "action": "upsert_row",
          "start_time": "09:00",
          "end_time": "09:45",
          "default_label": "Circle Time"
        }
        """
    )
    let week = try await client.timetableWeek(weekDate: weekDate)
    let rowId = try #require(week.rows.first?.id)
    let operations = assetIds.map { assetId in
        """
        {
          "action": "add",
          "destination": "slot",
          "week_row_id": "\(rowId)",
          "weekday": "\(weekday)",
          "item_kind": "asset",
          "item_id": "\(assetId)"
        }
        """
    }.joined(separator: ",")
    try await callRealMCPTool(
        client: client,
        name: "schedule_timetable_items",
        argumentsJSON: """
        {
          "week_date": "\(weekDate)",
          "operations": [\(operations)]
        }
        """
    )
}

/// Seeds a Vault Print Profile directly into `vault.db` before `CubbyClient` opens it (since Print
/// Profile CRUD stays on the MacBook per `ADR-0017`).
private func seedPrintProfileBeforeOpeningClient(
    storage: PrivateVaultStorage,
    id: String,
    name: String,
    paperSize: String,
    paperSource: String,
    copies: Int,
    colorMode: String,
    duplexMode: String,
    scalingMode: String
) async throws {
    // Let Rust create and migrate `vault.db`, then drop the temporary client before opening SQLite.
    do {
        _ = try await CubbyClient.openPrivateVault(storage: storage)
    }
    let dbURL = storage.vaultDirectoryURL.appendingPathComponent("vault.db", isDirectory: false)
    var db: OpaquePointer?
    guard sqlite3_open_v2(dbURL.path, &db, SQLITE_OPEN_READWRITE, nil) == SQLITE_OK, let db else {
        throw MobilePrintError.invalidDocument("Failed to open test vault.db for profile seeding")
    }
    defer { sqlite3_close_v2(db) }

    let sql = """
    INSERT INTO print_profiles (
        id, name, paper_size, paper_source, copies, color_mode, duplex_mode, scaling_mode, created_at, updated_at
    ) VALUES (
        '\(id)', '\(name)', '\(paperSize)', '\(paperSource)', \(copies), '\(colorMode)', '\(duplexMode)', '\(scalingMode)',
        '2026-12-14T08:00:00Z', '2026-12-14T08:00:00Z'
    );
    """
    guard sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK else {
        let message = sqlite3_errmsg(db).map { String(cString: $0) } ?? "unknown sqlite error"
        throw MobilePrintError.invalidDocument("Failed seeding print profile: \(message)")
    }
}

private func makePrintTestHarness(
    storage: PrivateVaultStorage,
    client: CubbyClient,
    printers: [FfiProvisionedPrinter],
    transport: ScriptedDirectPrinterTransport,
    allowedLocalPdfRootURL: URL? = nil
) throws -> (
    coordinator: MobilePrintCoordinator,
    printerStore: ProvisionedPrinterStore,
    officeCache: OfficePdfCacheStore,
    keychain: StubOperateKeychainStore
) {
    let keychain = StubOperateKeychainStore()
    let printerStore = ProvisionedPrinterStore(storage: storage, keychainStore: keychain)
    let officeCache = OfficePdfCacheStore(storage: storage)
    try printerStore.replaceAll(
        from: FfiPrintProvisioningPayload(
            schemaVersion: 1,
            provisionedAt: "2026-12-14T08:00:00Z",
            printers: printers
        )
    )
    let coordinator = MobilePrintCoordinator(
        client: client,
        printerStore: printerStore,
        officePdfCache: officeCache,
        transport: transport,
        allowedLocalPdfRootURL: allowedLocalPdfRootURL
    )
    return (coordinator, printerStore, officeCache, keychain)
}

// MARK: - PrintBatchStore & MobilePdfPrintPreparer Suites (Real Rust Vault)

@Suite("PrintBatchStore & MobilePdfPrintPreparer (Real Rust Vault)")
struct PrintBatchStoreTests {

    @Test("Hard blocks (missing auth, safety cap, invalid page range) can NEVER be overridden")
    func hardBlocksCannotBeOverridden() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-hardblocks")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        let worksheet = try await seedRealPdfAsset(
            client: client,
            filename: "worksheet.pdf",
            title: "Weather Worksheet",
            pageCount: 4
        )
        _ = try await client.updateAssetPrintDefaults(
            assetId: worksheet.id,
            profileId: nil,
            overrides: FfiPrintSettingsPatch(paperSize: .a4, copies: 10, duplexMode: .oneSided)
        )
        try await scheduleAssetsOnTimetableDay(
            client: client,
            weekDate: "2026-12-14",
            weekday: "tuesday",
            assetIds: [worksheet.id]
        )

        let target = MobilePrintBatchTarget.timetableDay(isoDate: "2026-12-15")

        // 1. Missing auth preset -> hard blocked even if overrideIppPreflight = true
        let unauthTransport = ScriptedDirectPrinterTransport()
        let unauthHarness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [makeProvisionedFfiPrinter(authStatus: .missingPreset)],
            transport: unauthTransport
        )
        let unauthStore = PrintBatchStore(
            target: target,
            coordinator: unauthHarness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await unauthStore.load()
        unauthStore.overrideIppPreflight = true

        #expect(unauthStore.rows.count == 1)
        #expect(unauthStore.rows[0].pageCount == 4)
        #expect(unauthStore.hardBlocks.contains(where: { $0.id == "auth-missing" }))
        #expect(!unauthStore.canSubmit)
        await unauthStore.requestSubmit()
        #expect(unauthTransport.submittedJobs.isEmpty)

        // 2. Ready auth, but safety cap exceeded & invalid page range -> hard blocked even with override
        let cappedTransport = ScriptedDirectPrinterTransport()
        let cappedHarness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [
                makeProvisionedFfiPrinter(
                    authStatus: .ready,
                    maxCopiesPerItem: 5,
                    maxTotalSheetsPerBatch: 12
                )
            ],
            transport: cappedTransport
        )
        let cappedStore = PrintBatchStore(
            target: target,
            coordinator: cappedHarness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await cappedStore.load()
        cappedStore.overrideIppPreflight = true

        // 10 copies > maxCopiesPerItem (5), 40 sheets > maxTotalSheetsPerBatch (12)
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "copies-cap-\(worksheet.id)" }))
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "sheets-cap" }))
        #expect(!cappedStore.canSubmit)

        // Lower copies within cap, then enter reversed page range -> still hard blocked
        cappedStore.updateSettings(for: worksheet.id) {
            $0.updating(copies: 2, pageRange: .some("5-2"))
        }
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "range-\(worksheet.id)" }))
        #expect(!cappedStore.canSubmit)

        // Out-of-bounds page range on 4-page PDF -> still hard blocked
        cappedStore.updateSettings(for: worksheet.id) {
            $0.updating(pageRange: .some("1-6"))
        }
        #expect(cappedStore.hardBlocks.contains(where: { $0.id == "range-\(worksheet.id)" }))
        #expect(!cappedStore.canSubmit)

        // Valid range within caps -> submittable
        cappedStore.updateSettings(for: worksheet.id) {
            $0.updating(pageRange: .some("1-3"))
        }
        #expect(cappedStore.hardBlocks.isEmpty)
        #expect(cappedStore.canSubmit)
    }

    @Test("Non-blocking IPP warnings keep Print enabled while transient IPP blocks require explicit override")
    func warningsVsTransientIppOverride() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-ipp")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        let poster = try await seedRealPdfAsset(
            client: client,
            filename: "poster.pdf",
            title: "Seasons Poster",
            pageCount: 1
        )
        _ = try await client.updateAssetPrintDefaults(
            assetId: poster.id,
            profileId: nil,
            overrides: FfiPrintSettingsPatch(paperSize: .a3, copies: 1, colorMode: .color)
        )

        let warningStatus = FfiPrinterStatus(
            printerId: "school-c458",
            reachable: true,
            state: .idle,
            acceptingJobs: true,
            warnings: ["Low Paper Tray 1", "Toner Filter Full"]
        )
        let transport = ScriptedDirectPrinterTransport(
            statusByPrinterId: ["school-c458": warningStatus]
        )
        let harness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [makeProvisionedFfiPrinter()],
            transport: transport
        )
        let store = PrintBatchStore(
            target: .asset(assetId: poster.id),
            coordinator: harness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.nonBlockingWarnings == ["Low Paper Tray 1", "Toner Filter Full"])
        #expect(store.transientIppBlocks.isEmpty)
        #expect(store.canSubmit)

        // Copier goes offline / unreachable -> blocked by default
        transport.setStatus(
            .unreachable(printerId: "school-c458", message: "Copier unreachable — join school Wi-Fi."),
            for: "school-c458"
        )
        await store.refreshPrinterStatus()

        #expect(!store.transientIppBlocks.isEmpty)
        #expect(store.hardBlocks.isEmpty)
        #expect(!store.canSubmit)

        // Explicit IPP override unlocks submission; Keychain PJL auth is hydrated only at transport seam
        store.overrideIppPreflight = true
        #expect(store.canSubmit)

        await store.requestSubmit()
        #expect(transport.submittedJobs.count == 1)
        #expect(transport.submittedJobs[0].jobName == "Seasons Poster")
        #expect(transport.submittedJobs[0].printer.pjlAuthLines.contains { $0.contains("OPAQUE_ENCRYPTED_TOKEN") })
        #expect(store.state == .completed(sentCount: 1, prepMarkedCount: 0))
    }

    @Test("Large-batch 50-sheet two-tap confirmation guard prevents accidental single-tap print")
    func largeBatchTwoTapGuard() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-large")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        // 4 pages duplex = 2 sheets/copy * 25 copies = 50 sheets
        let packet = try await seedRealPdfAsset(
            client: client,
            filename: "packet.pdf",
            title: "Phonics Packet",
            pageCount: 4
        )
        _ = try await client.updateAssetPrintDefaults(
            assetId: packet.id,
            profileId: nil,
            overrides: FfiPrintSettingsPatch(copies: 25, duplexMode: .twoSidedLongEdge)
        )

        let transport = ScriptedDirectPrinterTransport()
        let harness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [makeProvisionedFfiPrinter()],
            transport: transport
        )
        let store = PrintBatchStore(
            target: .asset(assetId: packet.id),
            coordinator: harness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.totalEstimatedSheets == 50)
        #expect(store.requiresLargeBatchConfirmation)
        #expect(!store.awaitingLargeBatchConfirmation)

        // First tap arms confirmation without submitting
        await store.requestSubmit()
        #expect(store.awaitingLargeBatchConfirmation)
        #expect(transport.submittedJobs.isEmpty)

        // Editing copies resets the armed confirmation
        store.updateSettings(for: packet.id) { $0.updating(copies: 26) }
        #expect(!store.awaitingLargeBatchConfirmation)

        // Re-arm and confirm on second tap
        await store.requestSubmit()
        #expect(store.awaitingLargeBatchConfirmation)
        await store.requestSubmit()

        #expect(!store.awaitingLargeBatchConfirmation)
        #expect(transport.submittedJobs.count == 1)
        #expect(transport.submittedJobs[0].settings.copies == 26)
        #expect(store.state == .completed(sentCount: 1, prepMarkedCount: 0))
    }

    @Test("Halt-on-first-error + Retry Remaining never duplicates already-succeeded jobs and marks real Vault weekly print Prep Steps")
    func haltOnErrorAndRetryRemaining() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-retry")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        let a1 = try await seedRealPdfAsset(client: client, filename: "a.pdf", title: "Sheet A", pageCount: 1)
        let a2 = try await seedRealPdfAsset(client: client, filename: "b.pdf", title: "Sheet B", pageCount: 2)
        let a3 = try await seedRealPdfAsset(client: client, filename: "c.pdf", title: "Sheet C", pageCount: 1)

        for assetId in [a1.id, a2.id, a3.id] {
            try await callRealMCPTool(
                client: client,
                name: "update_asset_prep_config",
                argumentsJSON: #"{"asset_id":"\#(assetId)","steps":["print"]}"#
            )
        }
        try await scheduleAssetsOnTimetableDay(
            client: client,
            weekDate: "2026-12-14",
            weekday: "tuesday",
            assetIds: [a1.id, a2.id, a3.id]
        )

        let transport = ScriptedDirectPrinterTransport(failJobNames: ["Sheet B"])
        let harness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [makeProvisionedFfiPrinter()],
            transport: transport
        )
        var mutationNotifications = 0
        let store = PrintBatchStore(
            target: .timetableDay(isoDate: "2026-12-15"),
            coordinator: harness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            onVaultDidMutate: { mutationNotifications += 1 }
        )
        await store.load()

        #expect(store.weekStartDate == "2026-12-14")
        #expect(store.rows.map(\.item.title) == ["Sheet A", "Sheet B", "Sheet C"])

        // First attempt: Sheet A succeeds, Sheet B fails, Sheet C is never sent
        await store.requestSubmit()

        #expect(transport.submittedJobs.map(\.jobName) == ["Sheet A"])
        if case .halted(let sentCount, let failedItemId, let remainingCount, _) = store.state {
            #expect(sentCount == 1)
            #expect(failedItemId == a2.id)
            #expect(remainingCount == 2)
        } else {
            Issue.record("Expected halted state, got \(store.state)")
        }
        #expect(store.rows[0].isSucceeded)
        if case .failed = store.rows[1].submissionStatus {} else {
            Issue.record("Expected row 1 failed")
        }
        #expect(store.rows[2].submissionStatus == .unsent)

        // Verify real Vault marked ONLY Sheet A's print Prep Step complete so far.
        let prepAfterHalt = try await client.prepChecklist(
            weekDate: "2026-12-14",
            todayOverride: "2026-12-15"
        )
        let printDoneAfterHalt = Set(
            prepAfterHalt.items
                .filter { $0.steps.first(where: { $0.step == "print" })?.isCompleted == true }
                .map(\.assetId)
        )
        #expect(printDoneAfterHalt == [a1.id])

        // Network recovers -> Retry Remaining sends ONLY Sheet B and Sheet C (never duplicates Sheet A!)
        transport.setFailJobNames([])
        await store.retryRemaining()

        #expect(transport.submittedJobs.map(\.jobName) == ["Sheet A", "Sheet B", "Sheet C"])
        #expect(store.state == .completed(sentCount: 3, prepMarkedCount: 2))
        #expect(mutationNotifications >= 2)

        // Verify real Vault now marks ALL three Assets' print Prep Steps complete!
        let prepAfterRetry = try await client.prepChecklist(
            weekDate: "2026-12-14",
            todayOverride: "2026-12-15"
        )
        let printDoneAfterRetry = Set(
            prepAfterRetry.items
                .filter { $0.steps.first(where: { $0.step == "print" })?.isCompleted == true }
                .map(\.assetId)
        )
        #expect(printDoneAfterRetry == Set([a1.id, a2.id, a3.id]))
    }

    @Test("Save as Default persists sparse diff + Print Profile back to real Vault and resets modified flag")
    func saveAsDefaultPersistsDiff() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-save-default")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        try await seedPrintProfileBeforeOpeningClient(
            storage: storage,
            id: "prof-worksheet",
            name: "Class Worksheet",
            paperSize: "a4",
            paperSource: "auto",
            copies: 20,
            colorMode: "grayscale",
            duplexMode: "twoSidedLongEdge",
            scalingMode: "actualSize"
        )

        let client = try await CubbyClient.openPrivateVault(storage: storage)
        let craft = try await seedRealPdfAsset(
            client: client,
            filename: "craft.pdf",
            title: "Leaf Craft",
            pageCount: 2
        )

        let transport = ScriptedDirectPrinterTransport()
        let harness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [makeProvisionedFfiPrinter()],
            transport: transport
        )
        var didMutate = false
        let store = PrintBatchStore(
            target: .asset(assetId: craft.id),
            coordinator: harness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            onVaultDidMutate: { didMutate = true }
        )
        await store.load()

        #expect(store.profiles.map(\.id) == ["prof-worksheet"])
        #expect(!store.rows[0].isModifiedFromBaseline)

        // Apply real Vault Print Profile and override paperSource to Bypass Tray
        store.applyProfile("prof-worksheet", to: craft.id)
        store.updateSettings(for: craft.id) { $0.updating(paperSource: .bypassTray) }
        #expect(store.rows[0].isModifiedFromBaseline)

        await store.saveRowAsDefault(rowId: craft.id)

        #expect(!store.rows[0].isModifiedFromBaseline)
        #expect(store.rows[0].saveDefaultFeedback == "Saved as default")
        #expect(didMutate)

        // Re-resolve from real Rust Vault to prove the profile link + sparse override persisted in SQLite.
        let reloaded = try await harness.coordinator.resolveBatch(target: .asset(assetId: craft.id))
        let reloadedItem = try #require(reloaded.items.first)
        #expect(reloadedItem.profileId == "prof-worksheet")
        #expect(reloadedItem.profileName == "Class Worksheet")
        #expect(reloadedItem.effectiveSettings.copies == 20)
        #expect(reloadedItem.effectiveSettings.duplexMode == .twoSidedLongEdge)
        #expect(reloadedItem.effectiveSettings.paperSource == .bypassTray)
    }

    @Test("Fresh cached Office Assets stay printable while stale SHA-256 and uncached Office Assets move into Skipped")
    func officeAssetCachingClassification() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-print-office")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        let freshDocBytes = Data("Fresh Morning Slides PPTX bytes".utf8)
        let staleDocBytes = Data("Updated Stale Worksheet DOCX bytes".utf8)
        let uncachedDocBytes = Data("Uncached Next Month Plan DOCX bytes".utf8)

        let cachedOffice = try await seedRealOfficeAsset(
            client: client,
            tempDir: tempDir.url,
            filename: "morning-slides.pptx",
            title: "Morning Slides",
            contents: freshDocBytes
        )
        let staleOffice = try await seedRealOfficeAsset(
            client: client,
            tempDir: tempDir.url,
            filename: "stale-sheet.docx",
            title: "Stale Worksheet",
            contents: staleDocBytes
        )
        let uncachedOffice = try await seedRealOfficeAsset(
            client: client,
            tempDir: tempDir.url,
            filename: "next-month.docx",
            title: "Next Month Plan",
            contents: uncachedDocBytes
        )

        try await scheduleAssetsOnTimetableDay(
            client: client,
            weekDate: "2026-12-14",
            weekday: "tuesday",
            assetIds: [cachedOffice.id, staleOffice.id, uncachedOffice.id]
        )

        let transport = ScriptedDirectPrinterTransport()
        let harness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [makeProvisionedFfiPrinter()],
            transport: transport
        )

        // Seed Office PDF cache with one matching SHA-256 entry and one stale SHA-256 entry.
        try FileManager.default.createDirectory(
            at: harness.officeCache.cacheDirectoryURL,
            withIntermediateDirectories: true
        )
        let freshPdfURL = harness.officeCache.cacheDirectoryURL
            .appendingPathComponent("\(cachedOffice.id).pdf", isDirectory: false)
        let stalePdfURL = harness.officeCache.cacheDirectoryURL
            .appendingPathComponent("\(staleOffice.id).pdf", isDirectory: false)
        try writeSamplePDF(to: freshPdfURL, pageCount: 3)
        try writeSamplePDF(to: stalePdfURL, pageCount: 2)

        let freshSha = SHA256.hash(data: freshDocBytes).map { String(format: "%02x", $0) }.joined()
        let wrongSha = SHA256.hash(data: Data("old-version-bytes".utf8))
            .map { String(format: "%02x", $0) }.joined()

        let manifestData = try JSONEncoder().encode([
            OfficePdfCacheStore.CachedEntry(
                assetId: cachedOffice.id,
                sourceSha256: freshSha,
                pdfSha256: "pdf-sha-1",
                pdfSizeBytes: 1024,
                convertedAt: "2026-12-14T08:00:00Z",
                localPdfPath: freshPdfURL.path
            ),
            OfficePdfCacheStore.CachedEntry(
                assetId: staleOffice.id,
                sourceSha256: wrongSha,
                pdfSha256: "pdf-sha-2",
                pdfSizeBytes: 1024,
                convertedAt: "2026-12-14T08:00:00Z",
                localPdfPath: stalePdfURL.path
            ),
        ])
        try manifestData.write(to: harness.officeCache.manifestURL, options: [.atomic])

        let store = PrintBatchStore(
            target: .timetableDay(isoDate: "2026-12-15"),
            coordinator: harness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.rows.map(\.id) == [cachedOffice.id])
        #expect(store.rows[0].pageCount == 3)
        #expect(Set(store.skipped.map(\.assetId)) == Set([staleOffice.id, uncachedOffice.id]))
        for skipped in store.skipped {
            #expect(skipped.reason == FfiSkippedPrintItem.officeNotCachedReason)
        }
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
        let duplexSettings = FfiPrintSettings(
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
        #expect(abs(firstPageBounds.width - FfiPrintPaperSize.a3.widthPoints) < 2.0)
        #expect(abs(firstPageBounds.height - FfiPrintPaperSize.a3.heightPoints) < 2.0)

        // Real PNG image (landscape 300x200) -> wrap into A4 landscape PDF
        let pngURL = tempDir.url.appendingPathComponent("flashcard.png")
        try writeSamplePNG(to: pngURL, width: 300, height: 200)

        let preparedImg = try MobilePdfPrintPreparer.prepareJob(
            source: MobilePrintSourceDocument(url: pngURL, format: .image),
            settings: FfiPrintSettings(paperSize: .a4, copies: 2, scalingMode: .fitToPage),
            itemId: "img-1",
            assetId: "img-1",
            title: "Flashcard Photo"
        )
        #expect(preparedImg.pageCount == 1)
        #expect(preparedImg.sheetCount == 2)
        let imgDoc = try #require(PDFDocument(data: preparedImg.pdfData))
        #expect(imgDoc.pageCount == 1)
        let imgPageBounds = try #require(imgDoc.page(at: 0)?.bounds(for: .mediaBox))
        #expect(abs(imgPageBounds.width - FfiPrintPaperSize.a4.heightPoints) < 2.0)
        #expect(abs(imgPageBounds.height - FfiPrintPaperSize.a4.widthPoints) < 2.0)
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
        let previewsRoot = storage.localStateDirectoryURL
            .appendingPathComponent("GeminiPreviews", isDirectory: true)
        let previewsDir = previewsRoot.appendingPathComponent("thread-1", isDirectory: true)
        try FileManager.default.createDirectory(at: previewsDir, withIntermediateDirectories: true)
        let previewPDF = previewsDir.appendingPathComponent("worksheet-v2.pdf")
        try writeSamplePDF(to: previewPDF, pageCount: 2)

        let transport = ScriptedDirectPrinterTransport(
            statusByPrinterId: [
                "c458": FfiPrinterStatus(
                    printerId: "c458",
                    reachable: true,
                    state: .stopped,
                    acceptingJobs: false,
                    blockingErrors: ["Copier is stopped."]
                )
            ]
        )
        let harness = try makePrintTestHarness(
            storage: storage,
            client: client,
            printers: [
                makeProvisionedFfiPrinter(
                    id: "c458",
                    maxCopiesPerItem: 60,
                    maxTotalSheetsPerBatch: 200
                )
            ],
            transport: transport,
            allowedLocalPdfRootURL: previewsRoot
        )

        let target = MobilePrintBatchTarget.localPdf(
            filePath: previewPDF.path,
            title: "Colour Patterns Worksheet V2"
        )
        let store = PrintBatchStore(
            target: target,
            coordinator: harness.coordinator,
            backgroundTaskRunner: StubOperateBackgroundRunner()
        )
        await store.load()

        #expect(store.rows.count == 1)
        #expect(store.rows[0].isUnsavedLocalFile)
        #expect(store.rows[0].pageCount == 2)
        #expect(store.weekStartDate == nil)

        // 1. Preflight failure blocks submission until copier recovers or override is toggled.
        #expect(store.isBlockedByTransientIpp)
        #expect(!store.canSubmit)

        // 2. Saving as default is a no-op for unsaved local preview PDFs.
        store.updateSettings(for: store.rows[0].id) { $0.updating(copies: 30) }
        await store.saveRowAsDefault(rowId: store.rows[0].id)
        #expect(store.rows[0].saveDefaultFeedback == nil)

        // 3. Recover copier -> large batch (30 copies * 2 pages = 60 sheets >= 50) requires confirmation.
        transport.setStatus(
            FfiPrinterStatus(printerId: "c458", reachable: true, state: .idle, acceptingJobs: true),
            for: "c458"
        )
        await store.refreshPrinterStatus()
        #expect(store.canSubmit)
        #expect(store.requiresLargeBatchConfirmation)

        await store.requestSubmit()
        #expect(store.awaitingLargeBatchConfirmation)
        #expect(transport.submittedJobs.isEmpty)

        // Cancel large-batch confirmation -> still nothing submitted.
        store.cancelLargeBatchConfirmation()
        #expect(!store.awaitingLargeBatchConfirmation)
        #expect(transport.submittedJobs.isEmpty)

        // Confirm and submit -> sends prepared PDF bytes without touching Vault or Prep Checklist.
        await store.requestSubmit()
        await store.requestSubmit()
        #expect(transport.submittedJobs.count == 1)
        #expect(!transport.submittedJobs[0].pdfBytes.isEmpty)
        #expect(transport.submittedJobs[0].jobName == "Colour Patterns Worksheet V2")

        let libraryAfter = try await client.library()
        #expect(libraryAfter.assets.isEmpty)

        // 4. MobilePrintCoordinator confines .localPdf strictly to GeminiPreviews/ + .pdf extension.
        let sqliteURL = storage.localStateDirectoryURL.appendingPathComponent("gemini_chat.sqlite")
        try Data("sqlite".utf8).write(to: sqliteURL)
        await #expect(throws: MobilePrintError.self) {
            _ = try await harness.coordinator.resolveBatch(
                target: .localPdf(filePath: sqliteURL.path, title: "Database")
            )
        }

        let txtURL = previewsDir.appendingPathComponent("notes.txt")
        try Data("plain text".utf8).write(to: txtURL)
        await #expect(throws: MobilePrintError.self) {
            _ = try await harness.coordinator.resolveBatch(
                target: .localPdf(filePath: txtURL.path, title: "Text")
            )
        }

        let outsideURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-outside-\(UUID().uuidString).pdf")
        try writeSamplePDF(to: outsideURL, pageCount: 1)
        defer { try? FileManager.default.removeItem(at: outsideURL) }

        await #expect(throws: MobilePrintError.self) {
            _ = try await harness.coordinator.resolveBatch(
                target: .localPdf(filePath: outsideURL.path, title: "Outside")
            )
        }
    }
}
