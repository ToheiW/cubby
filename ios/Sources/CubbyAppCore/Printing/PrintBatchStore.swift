import CubbyClient
import CubbySync
import Foundation
import Observation
import os

// MARK: - State Machine, Row & Preflight Models

/// State machine shared by `PrintBatchStore` and `PrintBatchSheetView`.
public nonisolated enum MobilePrintBatchState: Equatable, Sendable {
    case idle
    case loading
    case preparing(current: Int, total: Int, label: String)
    case submitting(current: Int, total: Int, label: String)
    case completed(sentCount: Int, prepMarkedCount: Int)
    case halted(sentCount: Int, failedItemId: String?, remainingCount: Int, error: String)

    public var isRunning: Bool {
        switch self {
        case .loading, .preparing, .submitting: true
        case .idle, .completed, .halted: false
        }
    }
}

public nonisolated enum PrintRowSubmissionStatus: Equatable, Hashable, Sendable {
    case pending
    case preparing
    case submitting
    case succeeded
    case failed(String)
    case unsent
}

/// Editable row state for one printable **Asset** inside `PrintBatchSheetView`.
public nonisolated struct PrintBatchRow: Identifiable, Equatable, Hashable, Sendable {
    public var id: String { item.assetId }
    public let item: FfiPrintBatchItem
    public let isUnsavedLocalFile: Bool
    public var isSelected: Bool
    public let isAlreadyReady: Bool
    public var selectedProfileId: String?
    public var settings: FfiPrintSettings
    public var baselineProfileId: String?
    public var baselineSettings: FfiPrintSettings
    public var pageCount: Int?
    /// Resolved local PDF URL when `item.assetKind == .office` (from out-of-Vault iPhone cache).
    public var cachedOfficeURL: URL?
    public var submissionStatus: PrintRowSubmissionStatus
    public var isSavingDefault: Bool
    public var saveDefaultFeedback: String?
    public var saveDefaultError: String?

    public init(
        item: FfiPrintBatchItem,
        isUnsavedLocalFile: Bool = false,
        isSelected: Bool,
        isAlreadyReady: Bool,
        selectedProfileId: String?,
        settings: FfiPrintSettings,
        pageCount: Int? = nil,
        cachedOfficeURL: URL? = nil,
        submissionStatus: PrintRowSubmissionStatus = .pending
    ) {
        self.item = item
        self.isUnsavedLocalFile = isUnsavedLocalFile
        self.isSelected = isSelected
        self.isAlreadyReady = isAlreadyReady
        self.selectedProfileId = selectedProfileId
        self.settings = settings
        self.baselineProfileId = selectedProfileId
        self.baselineSettings = settings
        self.pageCount = pageCount
        self.cachedOfficeURL = cachedOfficeURL
        self.submissionStatus = submissionStatus
        self.isSavingDefault = false
        self.saveDefaultFeedback = nil
        self.saveDefaultError = nil
    }

    public var isModifiedFromBaseline: Bool {
        selectedProfileId != baselineProfileId || settings != baselineSettings
    }

    /// Inline validation error for this row's page range, if invalid.
    public var pageRangeError: String? {
        do {
            _ = try MobilePdfPrintPreparer.parsePageRange(settings.pageRange, pageCount: pageCount)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// Estimated sheets for this row (falls back to 1 page when page count is not yet known).
    public var estimatedSheets: Int {
        let effectivePages = max(1, pageCount ?? 1)
        return MobilePdfPrintPreparer.estimatedSheetCount(
            pageCount: effectivePages,
            settings: settings
        )
    }

    public var isSucceeded: Bool {
        if case .succeeded = submissionStatus { return true }
        return false
    }
}

public nonisolated struct PrintHardBlock: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let recoveryAction: String

    public init(id: String, title: String, recoveryAction: String) {
        self.id = id
        self.title = title
        self.recoveryAction = recoveryAction
    }
}

// MARK: - Print Batch Store

/// `@Observable` `@MainActor` store powering `PrintBatchSheetView` across all iPhone print entry
/// points (Timetable Day, Prep Checklist Remaining, Lesson, Asset Group, Asset, Temporary Preview,
/// and Inbox PDFs/images).
///
/// Enforces the strict preflight contract:
/// - **Hard blocks** (NEVER bypassable): no provisioned printer, missing/incomplete copier auth,
///   0 checked items, invalid page range, copies out of range / above `maxCopiesPerItem`, or
///   total sheets above `maxTotalSheetsPerBatch`.
/// - **Transient IPP blocks** (overrideable ONLY via explicit `overrideIppPreflight` toggle):
///   copier unreachable / off school Wi-Fi, stopped, or not accepting jobs.
/// - **Non-blocking warnings**: low paper, low toner, toner filter full, etc.
/// - **Large-batch guard**: two-tap confirmation when total sheets >= 50.
/// - **Background hygiene**: wraps prepare + sequential submit in `BackgroundSyncTaskRunner`
///   (`UIApplication.beginBackgroundTask` on iOS) with cooperative cancellation on expiration.
@Observable
public final class PrintBatchStore {
    public static let largeBatchSheetThreshold = 50

    public let target: MobilePrintBatchTarget
    public private(set) var title: String
    public private(set) var weekStartDate: String?

    public private(set) var printers: [ProvisionedPrinter] = []
    public private(set) var selectedPrinterId: String?
    public private(set) var printerStatus: FfiPrinterStatus?
    public private(set) var isLoadingPrinterStatus = false

    public private(set) var profiles: [FfiPrintProfile] = []
    public private(set) var rows: [PrintBatchRow] = []
    public private(set) var skipped: [FfiSkippedPrintItem] = []

    public var overrideIppPreflight = false
    public private(set) var awaitingLargeBatchConfirmation = false
    public private(set) var state: MobilePrintBatchState = .idle
    public private(set) var loadError: String?

    private let coordinator: MobilePrintCoordinator
    private let backgroundTaskRunner: any BackgroundSyncTaskRunner
    private let onVaultDidMutate: (@MainActor () -> Void)?

    private var activeCancellation: CubbySyncCancellation?
    private var statusGeneration: UInt64 = 0

    public init(
        target: MobilePrintBatchTarget,
        coordinator: MobilePrintCoordinator,
        backgroundTaskRunner: any BackgroundSyncTaskRunner = UIKitBackgroundSyncTaskRunner(),
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.target = target
        self.title = Self.defaultTitle(for: target)
        self.coordinator = coordinator
        self.backgroundTaskRunner = backgroundTaskRunner
        self.onVaultDidMutate = onVaultDidMutate
    }

    // MARK: - Derived State

    public var selectedPrinter: ProvisionedPrinter? {
        if let selectedPrinterId,
           let match = printers.first(where: { $0.id == selectedPrinterId })
        {
            return match
        }
        return printers.first(where: \.isDefault) ?? printers.first
    }

    public var toPrintRows: [PrintBatchRow] {
        rows.filter { !$0.isAlreadyReady }
    }

    public var alreadyReadyRows: [PrintBatchRow] {
        rows.filter(\.isAlreadyReady)
    }

    public var checkedRows: [PrintBatchRow] {
        rows.filter(\.isSelected)
    }

    /// Checked rows that have not yet succeeded (used for Retry Remaining).
    public var remainingCheckedRows: [PrintBatchRow] {
        rows.filter { $0.isSelected && !$0.isSucceeded }
    }

    public var totalEstimatedSheets: Int {
        checkedRows.reduce(0) { $0 + $1.estimatedSheets }
    }

    public var requiresLargeBatchConfirmation: Bool {
        totalEstimatedSheets >= Self.largeBatchSheetThreshold
    }

    /// Hard blocks that can NEVER be overridden.
    public var hardBlocks: [PrintHardBlock] {
        var blocks: [PrintHardBlock] = []

        guard let printer = selectedPrinter else {
            blocks.append(
                PrintHardBlock(
                    id: "no-printer",
                    title: "No Printer Provisioned",
                    recoveryAction: "Pair and sync with your MacBook in Settings to provision your school copier."
                )
            )
            return blocks
        }

        if !printer.authStatus.isUsable {
            let recovery: String
            switch printer.authStatus {
            case .missingPreset:
                recovery = "Save your copier Print Preset on your MacBook and sync again."
            case .incompleteCredentials:
                recovery = "Re-save your copier login preset on your MacBook and sync again."
            case .ready, .notRequired:
                recovery = ""
            }
            blocks.append(
                PrintHardBlock(
                    id: "auth-missing",
                    title: "Copier Authentication Missing",
                    recoveryAction: recovery
                )
            )
        }

        if checkedRows.isEmpty {
            blocks.append(
                PrintHardBlock(
                    id: "no-items",
                    title: "No Assets Selected",
                    recoveryAction: "Select at least one Asset to print."
                )
            )
        }

        for row in checkedRows {
            if let rangeError = row.pageRangeError {
                blocks.append(
                    PrintHardBlock(
                        id: "range-\(row.id)",
                        title: "\(row.item.title): Invalid Page Range",
                        recoveryAction: rangeError
                    )
                )
            }
            let copies = Int(row.settings.copies)
            if copies < 1 {
                blocks.append(
                    PrintHardBlock(
                        id: "copies-low-\(row.id)",
                        title: "\(row.item.title): Copies Must Be at Least 1",
                        recoveryAction: "Increase copies to at least 1 or uncheck this Asset."
                    )
                )
            } else if copies > printer.maxCopiesPerItem {
                blocks.append(
                    PrintHardBlock(
                        id: "copies-cap-\(row.id)",
                        title: "\(row.item.title): Exceeds Copy Cap (\(copies) > \(printer.maxCopiesPerItem))",
                        recoveryAction: "Lower copies to \(printer.maxCopiesPerItem) or fewer, or adjust the cap on your MacBook."
                    )
                )
            }
        }

        if totalEstimatedSheets > printer.maxTotalSheetsPerBatch {
            blocks.append(
                PrintHardBlock(
                    id: "sheets-cap",
                    title: "Exceeds Batch Sheet Cap (\(totalEstimatedSheets) > \(printer.maxTotalSheetsPerBatch) sheets)",
                    recoveryAction: "Uncheck items or reduce copies to stay within \(printer.maxTotalSheetsPerBatch) sheets."
                )
            )
        }

        return blocks
    }

    /// Transient IPP blocks (unreachable / stopped / not accepting jobs). Overrideable ONLY via
    /// the explicit `overrideIppPreflight` toggle.
    public var transientIppBlocks: [String] {
        guard let printer = selectedPrinter, printer.supportsIppStatus, let status = printerStatus else {
            return []
        }
        return status.transientBlockMessages
    }

    /// Non-blocking IPP warnings (low paper, low toner, toner filter full, etc.).
    public var nonBlockingWarnings: [String] {
        printerStatus?.warnings ?? []
    }

    public var isBlockedByTransientIpp: Bool {
        !transientIppBlocks.isEmpty && !overrideIppPreflight
    }

    /// `true` while the initial IPP status probe is still in flight for an IPP-capable printer so a
    /// fast tap cannot bypass an unreachable/stopped copier before the first check returns.
    public var isAwaitingInitialIppCheck: Bool {
        selectedPrinter?.supportsIppStatus == true
            && isLoadingPrinterStatus
            && printerStatus == nil
    }

    /// `true` only when no hard block exists, initial IPP preflight has resolved, AND either IPP
    /// is clear or explicitly overridden.
    public var canSubmit: Bool {
        !state.isRunning
            && loadError == nil
            && !isAwaitingInitialIppCheck
            && hardBlocks.isEmpty
            && !isBlockedByTransientIpp
    }

    public func profileName(for profileId: String?) -> String? {
        guard let profileId else { return nil }
        return profiles.first(where: { $0.id == profileId })?.name
    }

    // MARK: - Loading & Telemetry

    public func load() async {
        state = .loading
        loadError = nil
        awaitingLargeBatchConfirmation = false
        overrideIppPreflight = false

        do {
            async let printersTask = coordinator.listProvisionedPrinters()
            async let profilesTask = coordinator.listPrintProfiles()
            async let batchTask = coordinator.resolveBatch(target: target)

            let loadedPrinters = try await printersTask
            let loadedProfiles = try await profilesTask
            let batch = try await batchTask

            self.printers = loadedPrinters
            self.profiles = loadedProfiles
            self.selectedPrinterId = loadedPrinters.first(where: \.isDefault)?.id ?? loadedPrinters.first?.id
            self.title = batch.title
            self.weekStartDate = batch.weekStartDate

            var builtRows: [PrintBatchRow] = []
            var builtSkipped = batch.skipped
            let isUnsavedLocal = target.isUnsavedLocalFile

            for item in batch.items {
                var cachedOfficeURL: URL?
                var inspectURL: URL?

                switch item.assetKind {
                case .office:
                    if let cachedURL = await coordinator.cachedOfficePdfURL(
                        assetId: item.assetId,
                        expectedSourceSha256: item.sourceSha256
                    ) {
                        cachedOfficeURL = cachedURL
                        inspectURL = cachedURL
                    } else {
                        builtSkipped.append(
                            FfiSkippedPrintItem(
                                assetId: item.assetId,
                                title: item.title,
                                assetKind: .office,
                                reason: FfiSkippedPrintItem.officeNotCachedReason,
                                localFilePath: item.localFilePath.isEmpty ? nil : item.localFilePath
                            )
                        )
                        continue
                    }

                case .pdf, .image:
                    if !item.localFilePath.isEmpty {
                        inspectURL = URL(fileURLWithPath: item.localFilePath)
                    }

                case .audio, .text, .other:
                    continue
                }

                let pageCount: Int?
                if let inspectURL {
                    let kind = item.assetKind
                    pageCount = try? await CubbyBlockingExecutor.run {
                        MobilePdfPrintPreparer.inspectPageCount(at: inspectURL, kind: kind)
                    }
                } else {
                    pageCount = nil
                }

                let isAlreadyReady = item.alreadyReadyReason != nil
                builtRows.append(
                    PrintBatchRow(
                        item: item,
                        isUnsavedLocalFile: isUnsavedLocal,
                        isSelected: !isAlreadyReady,
                        isAlreadyReady: isAlreadyReady,
                        selectedProfileId: item.profileId,
                        settings: item.effectiveSettings,
                        pageCount: pageCount,
                        cachedOfficeURL: cachedOfficeURL
                    )
                )
            }

            self.rows = builtRows
            self.skipped = builtSkipped
            self.state = .idle

            CubbyLog.printing.info(
                "Loaded print batch title=\(batch.title, privacy: .public) rows=\(builtRows.count, privacy: .public) skipped=\(builtSkipped.count, privacy: .public)"
            )

            await refreshPrinterStatus()
        } catch {
            self.loadError = error.localizedDescription
            self.state = .idle
            CubbyLog.printing.error(
                "Failed loading print batch: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    public func selectPrinter(id: String) async {
        guard printers.contains(where: { $0.id == id }) else { return }
        selectedPrinterId = id
        overrideIppPreflight = false
        awaitingLargeBatchConfirmation = false
        await refreshPrinterStatus()
    }

    public func refreshPrinterStatus() async {
        guard let printer = selectedPrinter else {
            printerStatus = nil
            isLoadingPrinterStatus = false
            return
        }
        guard printer.supportsIppStatus else {
            printerStatus = nil
            isLoadingPrinterStatus = false
            return
        }

        statusGeneration &+= 1
        let generation = statusGeneration
        isLoadingPrinterStatus = true

        let status = await coordinator.queryPrinterStatus(printerId: printer.id)
        guard generation == statusGeneration, selectedPrinter?.id == printer.id else { return }

        printerStatus = status
        isLoadingPrinterStatus = false

        // Clear override automatically once the printer recovers.
        if status.transientBlockMessages.isEmpty {
            overrideIppPreflight = false
        }
    }

    // MARK: - Row Edits & Save as Default

    public func toggleRowSelection(rowId: String) {
        guard !state.isRunning, let index = rows.firstIndex(where: { $0.id == rowId }) else { return }
        rows[index].isSelected.toggle()
        awaitingLargeBatchConfirmation = false
    }

    public func updateSettings(
        for rowId: String,
        _ transform: (FfiPrintSettings) -> FfiPrintSettings
    ) {
        guard !state.isRunning, let index = rows.firstIndex(where: { $0.id == rowId }) else { return }
        rows[index].settings = transform(rows[index].settings)
        rows[index].saveDefaultFeedback = nil
        rows[index].saveDefaultError = nil
        awaitingLargeBatchConfirmation = false
    }

    public func applyProfile(_ profileId: String?, to rowId: String) {
        guard !state.isRunning, let index = rows.firstIndex(where: { $0.id == rowId }) else { return }
        rows[index].selectedProfileId = profileId
        if let profileId, let profile = profiles.first(where: { $0.id == profileId }) {
            // Preserve any explicit page range while adopting the Print Profile's recipe.
            let existingRange = rows[index].settings.pageRange
            rows[index].settings = profile.settings.updating(pageRange: .some(existingRange))
        }
        rows[index].saveDefaultFeedback = nil
        rows[index].saveDefaultError = nil
        awaitingLargeBatchConfirmation = false
    }

    /// Persists the row's current Print Profile link and per-Asset overrides back to the Vault.
    /// No-op for unsaved local preview PDFs (`ADR-0018`) and untriaged Inbox files.
    public func saveRowAsDefault(rowId: String) async {
        guard let index = rows.firstIndex(where: { $0.id == rowId }) else { return }
        let row = rows[index]
        guard !row.isUnsavedLocalFile else { return }
        guard row.pageRangeError == nil else {
            rows[index].saveDefaultError = row.pageRangeError
            return
        }

        let baseSettings: FfiPrintSettings
        if let profileId = row.selectedProfileId,
           let profile = profiles.first(where: { $0.id == profileId })
        {
            baseSettings = profile.settings
        } else {
            baseSettings = .default
        }

        let patch = FfiPrintSettingsPatch.diff(from: baseSettings, to: row.settings)

        rows[index].isSavingDefault = true
        rows[index].saveDefaultError = nil
        rows[index].saveDefaultFeedback = nil

        do {
            try await coordinator.saveAssetPrintDefaults(
                assetId: row.item.assetId,
                profileId: row.selectedProfileId,
                overrides: patch
            )
            if let currentIndex = rows.firstIndex(where: { $0.id == rowId }) {
                rows[currentIndex].baselineProfileId = rows[currentIndex].selectedProfileId
                rows[currentIndex].baselineSettings = rows[currentIndex].settings
                rows[currentIndex].isSavingDefault = false
                rows[currentIndex].saveDefaultFeedback = "Saved as default"
            }
            onVaultDidMutate?()
            CubbyLog.printing.info(
                "Saved Asset print defaults assetId=\(row.item.assetId, privacy: .public)"
            )
        } catch {
            if let currentIndex = rows.firstIndex(where: { $0.id == rowId }) {
                rows[currentIndex].isSavingDefault = false
                rows[currentIndex].saveDefaultError = error.localizedDescription
            }
            CubbyLog.printing.error(
                "Failed saving Asset print defaults: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    // MARK: - Batch Submission & Retry Remaining

    public func cancelLargeBatchConfirmation() {
        awaitingLargeBatchConfirmation = false
    }

    public func cancelActiveSubmission() {
        activeCancellation?.cancel()
    }

    /// Primary Print CTA entry point. Enforces hard blocks, IPP preflight, and >=50-sheet two-tap
    /// confirmation before executing the two-phase prepare + sequential submit pipeline.
    public func requestSubmit() async {
        guard canSubmit else { return }

        if requiresLargeBatchConfirmation && !awaitingLargeBatchConfirmation {
            awaitingLargeBatchConfirmation = true
            return
        }

        awaitingLargeBatchConfirmation = false
        let rowsToRun = checkedRows
        await executeBatch(rowsToRun: rowsToRun, isRetry: false)
    }

    /// Retries ONLY failed or unsent checked items — never duplicates items that already succeeded.
    public func retryRemaining() async {
        guard canSubmit else { return }
        awaitingLargeBatchConfirmation = false

        let remaining = remainingCheckedRows
        guard !remaining.isEmpty else { return }
        await executeBatch(rowsToRun: remaining, isRetry: true)
    }

    private func executeBatch(rowsToRun: [PrintBatchRow], isRetry: Bool) async {
        guard let printer = selectedPrinter, !rowsToRun.isEmpty else { return }

        let cancellation = CubbySyncCancellation()
        activeCancellation = cancellation
        defer { activeCancellation = nil }

        // Reset statuses for the rows we are about to run (keep prior `.succeeded` rows intact!).
        for row in rowsToRun {
            if let idx = rows.firstIndex(where: { $0.id == row.id }) {
                rows[idx].submissionStatus = .pending
            }
        }

        let alreadySucceededBeforeRun = isRetry
            ? rows.filter { $0.isSelected && $0.isSucceeded }.count
            : 0

        let coordinator = self.coordinator
        let target = self.target
        let total = rowsToRun.count

        do {
            try await backgroundTaskRunner.runWithBackgroundExpiration(
                name: "CubbyPrintBatch",
                cancellation: cancellation
            ) { [weak self] in
                guard let self else { return }

                // Phase 1: Prepare every item upfront via PDFKit before sending the first job.
                var preparedJobs: [MobilePreparedPrintJob] = []
                preparedJobs.reserveCapacity(total)

                for (offset, row) in rowsToRun.enumerated() {
                    if cancellation.isCancelled || Task.isCancelled {
                        self.markRemainingUnsent(from: offset, in: rowsToRun)
                        self.state = .halted(
                            sentCount: alreadySucceededBeforeRun,
                            failedItemId: row.id,
                            remainingCount: total - offset,
                            error: MobilePrintError.cancelled.localizedDescription
                        )
                        return
                    }

                    self.setRowStatus(row.id, to: .preparing)
                    self.state = .preparing(current: offset + 1, total: total, label: row.item.title)

                    do {
                        let source: MobilePrintSourceDocument
                        if row.item.assetKind == .office, let cachedURL = row.cachedOfficeURL {
                            source = MobilePrintSourceDocument(url: cachedURL, format: .pdf)
                        } else {
                            source = try await coordinator.prepareSource(
                                for: row.item,
                                target: target
                            )
                        }

                        let settings = row.settings
                        let itemId = row.id
                        let assetId = row.item.assetId
                        let itemTitle = row.item.title

                        let job = try await CubbyBlockingExecutor.run {
                            try MobilePdfPrintPreparer.prepareJob(
                                source: source,
                                settings: settings,
                                itemId: itemId,
                                assetId: assetId,
                                title: itemTitle
                            )
                        }
                        preparedJobs.append(job)
                    } catch {
                        let message = error.localizedDescription
                        self.setRowStatus(row.id, to: .failed(message))
                        self.markRemainingUnsent(from: offset + 1, in: rowsToRun)
                        self.state = .halted(
                            sentCount: alreadySucceededBeforeRun,
                            failedItemId: row.id,
                            remainingCount: total - offset,
                            error: message
                        )
                        return
                    }
                }

                // Phase 2: Sequential submit, halt on first error.
                var newlySucceededAssetIds: [String] = []
                var newlySucceededCount = 0

                for (offset, job) in preparedJobs.enumerated() {
                    if cancellation.isCancelled || Task.isCancelled {
                        self.setRowStatus(job.itemId, to: .failed(MobilePrintError.cancelled.localizedDescription))
                        self.markRemainingUnsent(from: offset + 1, in: rowsToRun)
                        if !newlySucceededAssetIds.isEmpty {
                            _ = await self.markPrepStepsCompleteIfApplicable(assetIds: newlySucceededAssetIds)
                        }
                        self.state = .halted(
                            sentCount: alreadySucceededBeforeRun + newlySucceededCount,
                            failedItemId: job.itemId,
                            remainingCount: total - offset,
                            error: MobilePrintError.cancelled.localizedDescription
                        )
                        return
                    }

                    self.setRowStatus(job.itemId, to: .submitting)
                    self.state = .submitting(current: offset + 1, total: total, label: job.title)

                    do {
                        _ = try await coordinator.submitPreparedJob(
                            job,
                            printerId: printer.id,
                            cancellation: cancellation
                        )
                        self.setRowStatus(job.itemId, to: .succeeded)
                        if !rowsToRun[offset].isUnsavedLocalFile {
                            newlySucceededAssetIds.append(job.assetId)
                        }
                        newlySucceededCount += 1
                    } catch {
                        let message = error.localizedDescription
                        self.setRowStatus(job.itemId, to: .failed(message))
                        self.markRemainingUnsent(from: offset + 1, in: rowsToRun)
                        if !newlySucceededAssetIds.isEmpty {
                            _ = await self.markPrepStepsCompleteIfApplicable(assetIds: newlySucceededAssetIds)
                        }
                        self.state = .halted(
                            sentCount: alreadySucceededBeforeRun + newlySucceededCount,
                            failedItemId: job.itemId,
                            remainingCount: total - offset,
                            error: message
                        )
                        CubbyLog.printing.error(
                            "Print batch halted on item=\(job.assetId, privacy: .public) error=\(message, privacy: .public)"
                        )
                        return
                    }
                }

                let prepMarkedCount = await self.markPrepStepsCompleteIfApplicable(
                    assetIds: newlySucceededAssetIds
                )
                let totalSent = alreadySucceededBeforeRun + newlySucceededCount
                self.state = .completed(sentCount: totalSent, prepMarkedCount: prepMarkedCount)
                CubbyLog.printing.info(
                    "Print batch completed sent=\(totalSent, privacy: .public) prepMarked=\(prepMarkedCount, privacy: .public)"
                )
            }
        } catch {
            let message = error.localizedDescription
            self.state = .halted(
                sentCount: alreadySucceededBeforeRun,
                failedItemId: rowsToRun.first?.id,
                remainingCount: rowsToRun.count,
                error: message
            )
        }
    }

    private func markPrepStepsCompleteIfApplicable(assetIds: [String]) async -> Int {
        guard let weekStartDate, !assetIds.isEmpty else { return 0 }
        do {
            let marked = try await coordinator.markPrintPrepStepsComplete(
                weekStartDate: weekStartDate,
                assetIds: assetIds
            )
            if marked > 0 {
                onVaultDidMutate?()
            }
            return marked
        } catch {
            CubbyLog.printing.error(
                "Failed marking print Prep Steps complete: \(error.localizedDescription, privacy: .public)"
            )
            return 0
        }
    }

    private func setRowStatus(_ rowId: String, to status: PrintRowSubmissionStatus) {
        if let index = rows.firstIndex(where: { $0.id == rowId }) {
            rows[index].submissionStatus = status
        }
    }

    private func markRemainingUnsent(from startIndex: Int, in rowsToRun: [PrintBatchRow]) {
        guard startIndex < rowsToRun.count else { return }
        for idx in startIndex ..< rowsToRun.count {
            setRowStatus(rowsToRun[idx].id, to: .unsent)
        }
    }

    private static func defaultTitle(for target: MobilePrintBatchTarget) -> String {
        switch target {
        case .timetableDay(let isoDate):
            if let parsed = CubbyISODate.parse(isoDate) {
                let weekday = CubbyISODate.isoWeekday(
                    year: parsed.year,
                    month: parsed.month,
                    day: parsed.day
                )
                let fullName = fullWeekdayName(for: weekday)
                return "Print \(fullName)"
            }
            return "Print Day"
        case .timetableWeekRemaining:
            return "Print Remaining"
        case .lesson:
            return "Print Lesson"
        case .assetGroup:
            return "Print Asset Group"
        case .asset:
            return "Print Asset"
        case .localPdf(_, let title):
            let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? "Print Preview" : trimmed
        case .inboxFile(_, _, let title, _):
            let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? "Print Inbox File" : trimmed
        }
    }

    private static func fullWeekdayName(for isoWeekday: Int) -> String {
        switch isoWeekday {
        case 1: "Monday"
        case 2: "Tuesday"
        case 3: "Wednesday"
        case 4: "Thursday"
        case 5: "Friday"
        case 6: "Saturday"
        case 7: "Sunday"
        default: "Day"
        }
    }
}
