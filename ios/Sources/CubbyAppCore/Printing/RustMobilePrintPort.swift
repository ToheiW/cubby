import CubbyClient
import Foundation
import os

/// Live Rust-backed `MobilePrintPort` + `MobilePrintHostCallback` (`ADR-0017`).
///
/// Strictly `nonisolated` and `Sendable`:
/// - All Vault batch resolution, Print Profile queries, Asset default mutations, Prep Step
///   marking, IPP `631` probes, and raw TCP `9100` PJL+PDF streams execute through `CubbyClient`
///   (`CubbyCore.xcframework` Tokio async/blocking pool) without ever blocking `MainActor` or
///   Swift's cooperative thread pool.
/// - Provisioned printer metadata lives outside the Vault in `CubbyLocal/provisioned-printers.json`
///   while opaque Konica Minolta `@PJL SET` auth lines stay strictly in `KeychainStore`.
/// - Office Asset PDFs are resolved exclusively from the bounded out-of-Vault `PrintPdfCache/`
///   and verified against `sourceSha256`.
public nonisolated final class RustMobilePrintPort: MobilePrintPort, MobilePrintHostCallback, Sendable {
    public let client: CubbyClient
    public let printerStore: ProvisionedPrinterStore
    public let officePdfCache: OfficePdfCacheStore
    public let allowedLocalPdfRootURL: URL?

    public init(
        client: CubbyClient,
        printerStore: ProvisionedPrinterStore,
        officePdfCache: OfficePdfCacheStore,
        allowedLocalPdfRootURL: URL? = nil
    ) {
        self.client = client
        self.printerStore = printerStore
        self.officePdfCache = officePdfCache
        self.allowedLocalPdfRootURL = allowedLocalPdfRootURL
    }

    // MARK: - MobilePrintPort

    public func listProvisionedPrinters() async throws -> [ProvisionedPrinter] {
        try await CubbyBlockingExecutor.run {
            try self.printerStore.loadUIPrinters()
        }
    }

    public func listPrintProfiles() async throws -> [MobilePrintProfile] {
        let profiles = try await client.listPrintProfiles()
        return profiles.map { profile in
            MobilePrintProfile(
                id: profile.id,
                name: profile.name,
                settings: Self.toMobileSettings(profile.settings)
            )
        }
    }

    public func resolveBatch(target: MobilePrintBatchTarget) async throws -> MobileResolvedPrintBatch {
        if case .inboxFile(let relativePath, let filePath, let rawTitle, let kind) = target {
            guard kind == .pdf || kind == .image else {
                throw MobilePrintError.fileMissing(rawTitle)
            }
            let trimmedTitle = rawTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            let displayTitle = trimmedTitle.isEmpty ? "Print Inbox File" : trimmedTitle
            let resolvedURL = try confinedVaultInboxFileURL(
                rawPath: filePath,
                title: displayTitle
            )
            let item = MobilePrintBatchItem(
                assetId: "inbox:\(relativePath)",
                title: displayTitle,
                kind: kind,
                filename: resolvedURL.lastPathComponent,
                localFilePath: resolvedURL.path,
                slotLabels: [],
                profileId: nil,
                profileName: nil,
                settings: .default,
                alreadyReadyReason: nil,
                isUnsavedLocalFile: true
            )
            return MobileResolvedPrintBatch(
                target: target,
                title: displayTitle,
                weekStartDate: nil,
                items: [item],
                skipped: []
            )
        }

        if case .localPdf(let filePath, let rawTitle) = target {
            let trimmedTitle = rawTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            let displayTitle = trimmedTitle.isEmpty ? "Print Preview" : trimmedTitle
            let resolvedURL = try confinedLocalPreviewPdfURL(
                rawPath: filePath,
                title: displayTitle
            )
            let item = MobilePrintBatchItem(
                assetId: "local-preview:\(resolvedURL.lastPathComponent)",
                title: displayTitle,
                kind: .pdf,
                filename: resolvedURL.lastPathComponent,
                localFilePath: resolvedURL.path,
                slotLabels: [],
                profileId: nil,
                profileName: nil,
                settings: .default,
                alreadyReadyReason: nil,
                isUnsavedLocalFile: true
            )
            return MobileResolvedPrintBatch(
                target: target,
                title: displayTitle,
                weekStartDate: nil,
                items: [item],
                skipped: []
            )
        }

        let ffiTarget = try Self.toFfiTarget(target)
        let resolved = try await client.resolvePrintBatch(target: ffiTarget)
        let items = resolved.items.compactMap { item -> MobilePrintBatchItem? in
            guard let kind = Self.toPrintAssetKind(item.assetKind) else { return nil }
            let slotLabels = item.slotContexts.map { ctx -> String in
                if let label = ctx.slotLabel, !label.isEmpty {
                    return label
                }
                return "\(ctx.dayName) \(ctx.timeLabel)"
            }
            let alreadyReadyReason: String?
            switch item.prepPrintState {
            case .alreadyPrinted:
                alreadyReadyReason = "Already printed this week"
            case .alreadyMade:
                alreadyReadyReason = "Marked Already Made"
            case .needsPrint, .noPrintNeeded:
                alreadyReadyReason = nil
            }

            let filename = URL(fileURLWithPath: item.localFilePath).lastPathComponent
            return MobilePrintBatchItem(
                assetId: item.assetId,
                title: item.title,
                kind: kind,
                filename: filename.isEmpty ? nil : filename,
                localFilePath: kind == .office ? nil : item.localFilePath,
                slotLabels: slotLabels,
                profileId: item.profileId,
                profileName: item.profileName,
                settings: Self.toMobileSettings(item.effectiveSettings),
                alreadyReadyReason: alreadyReadyReason
            )
        }

        let skipped = resolved.skipped.map { s in
            let filename = s.localFilePath.map { URL(fileURLWithPath: $0).lastPathComponent }
            return MobileSkippedPrintItem(
                assetId: s.assetId,
                title: s.title,
                reason: s.reason,
                filename: filename,
                localFilePath: s.localFilePath
            )
        }

        return MobileResolvedPrintBatch(
            target: target,
            title: resolved.title,
            weekStartDate: resolved.weekStartDate,
            items: items,
            skipped: skipped
        )
    }

    public func queryPrinterStatus(printerId: String) async -> MobilePrinterStatus {
        let ffiPrinters: [FfiProvisionedPrinter]
        do {
            ffiPrinters = try await CubbyBlockingExecutor.run {
                try self.printerStore.loadFfiPrintersWithAuth()
            }
        } catch {
            return .unreachable(
                printerId: printerId,
                message: "Could not read provisioned printer configuration."
            )
        }

        guard let printer = ffiPrinters.first(where: { $0.id == printerId }) else {
            return .unreachable(
                printerId: printerId,
                message: "Printer is no longer provisioned. Re-sync with your MacBook."
            )
        }

        do {
            let status = try await client.queryDirectPrinterStatus(printer: printer, timeoutMs: 3_000)
            return Self.toMobilePrinterStatus(status)
        } catch {
            return .unreachable(printerId: printerId, message: error.localizedDescription)
        }
    }

    public func cachedOfficePdfURL(assetId: String) async -> URL? {
        // Resolve the Asset's current source SHA-256 via Vault so stale cached PDFs are ignored.
        let expectedSha = try? await resolveCurrentAssetSourceSha256(assetId: assetId)
        return (try? await CubbyBlockingExecutor.run {
            self.officePdfCache.cachedPdfURL(
                assetId: assetId,
                expectedSourceSha256: expectedSha
            )
        }) ?? nil
    }

    public func preparePdfForItem(_ item: MobilePrintBatchItem) async throws -> MobilePrintSourceDocument {
        switch item.kind {
        case .office:
            guard let url = await cachedOfficePdfURL(assetId: item.assetId) else {
                throw MobilePrintError.officePdfNotCached(item.title)
            }
            return MobilePrintSourceDocument(url: url, format: .pdf)

        case .pdf:
            let url: URL
            if item.assetId.hasPrefix("inbox:") {
                url = try confinedVaultInboxFileURL(
                    rawPath: item.localFilePath,
                    title: item.title
                )
            } else if item.isUnsavedLocalFile {
                url = try confinedLocalPreviewPdfURL(
                    rawPath: item.localFilePath,
                    title: item.title
                )
            } else {
                url = try confinedVaultFileURL(for: item)
            }
            return MobilePrintSourceDocument(url: url, format: .pdf)

        case .image:
            let url = try confinedVaultFileURL(for: item)
            return MobilePrintSourceDocument(url: url, format: .image)
        }
    }

    public func submitPreparedJob(
        _ job: MobilePreparedPrintJob,
        printerId: String,
        cancellation: CubbySyncCancellation
    ) async throws -> MobilePrintSubmissionOutcome {
        if cancellation.isCancelled || Task.isCancelled {
            throw MobilePrintError.cancelled
        }

        let ffiPrinters = try await CubbyBlockingExecutor.run {
            try self.printerStore.loadFfiPrintersWithAuth()
        }
        guard let printer = ffiPrinters.first(where: { $0.id == printerId }) else {
            throw MobilePrintError.printerNotFound(printerId)
        }

        if printer.driverDialect == .konicaMinoltaC458
            && printer.authStatus != .notRequired
            && (printer.authStatus != .ready || printer.pjlAuthLines.isEmpty)
        {
            throw MobilePrintError.authMissing(printer.name)
        }

        let ffiSettings = Self.toFfiSettings(job.settings)
        do {
            let result = try await client.submitDirectPjlPdfJob(
                printer: printer,
                jobName: job.title,
                settings: ffiSettings,
                pdfBytes: job.pdfData,
                timeoutMs: 15_000
            )
            return MobilePrintSubmissionOutcome(
                itemId: job.itemId,
                jobReference: nil,
                bytesSent: Int(result.bytesSent)
            )
        } catch let ffiError as CubbyFfiError {
            switch ffiError {
            case .Cancelled:
                throw MobilePrintError.cancelled
            case .Validation(let message):
                throw MobilePrintError.submissionFailed(message)
            case .Network(let message):
                throw MobilePrintError.unreachable(message)
            default:
                throw MobilePrintError.submissionFailed(ffiError.localizedDescription)
            }
        }
    }

    public func saveAssetPrintDefaults(
        assetId: String,
        profileId: String?,
        overrides: MobilePrintSettingsPatch
    ) async throws {
        let ffiPatch = Self.toFfiPatch(overrides)
        _ = try await client.updateAssetPrintDefaults(
            assetId: assetId,
            profileId: profileId,
            overrides: ffiPatch
        )
    }

    public func markPrintPrepStepsComplete(
        weekStartDate: String,
        assetIds: [String]
    ) async throws -> Int {
        let count = try await client.markPrintPrepStepsComplete(
            weekStartDate: weekStartDate,
            assetIds: assetIds
        )
        return Int(count)
    }

    // MARK: - MobilePrintHostCallback (Embedded MCP `McpMode::EmbeddedMobile`)

    public func listProvisionedPrinters() throws -> [FfiProvisionedPrinter] {
        do {
            return try printerStore.loadFfiPrintersWithAuth()
        } catch {
            throw CubbyFfiError.Io(message: error.localizedDescription)
        }
    }

    public func resolveCachedOfficePdf(assetId: String) -> String? {
        officePdfCache.cachedPdfURL(assetId: assetId)?.path
    }

    public func preparePdfForPrint(
        sourcePath: String,
        assetKind: MobileAssetKind,
        settings: FfiPrintSettings
    ) throws -> Data {
        let url = URL(fileURLWithPath: sourcePath)
        let format: MobilePrintSourceDocument.Format = assetKind == .image ? .image : .pdf
        let source = MobilePrintSourceDocument(url: url, format: format)
        let mobileSettings = Self.toMobileSettings(settings)
        do {
            let prepared = try MobilePdfPrintPreparer.prepareJob(
                source: source,
                settings: mobileSettings,
                itemId: url.lastPathComponent,
                assetId: url.lastPathComponent,
                title: url.deletingPathExtension().lastPathComponent
            )
            return prepared.pdfData
        } catch {
            throw CubbyFfiError.Validation(message: error.localizedDescription)
        }
    }

    // MARK: - Helpers & Conversions

    private func confinedLocalPreviewPdfURL(rawPath: String?, title: String) throws -> URL {
        guard let rawPath, !rawPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw MobilePrintError.fileMissing(title)
        }
        guard let allowedRoot = allowedLocalPdfRootURL else {
            throw MobilePrintError.fileMissing(title)
        }
        let candidate = URL(fileURLWithPath: rawPath).standardizedFileURL.resolvingSymlinksInPath()
        let canonicalRoot = allowedRoot.standardizedFileURL.resolvingSymlinksInPath()
        let rootPrefix = canonicalRoot.path.hasSuffix("/")
            ? canonicalRoot.path
            : canonicalRoot.path + "/"
        var isDirectory: ObjCBool = false
        guard candidate.path.hasPrefix(rootPrefix),
              candidate.pathExtension.lowercased() == "pdf",
              FileManager.default.fileExists(atPath: candidate.path, isDirectory: &isDirectory),
              !isDirectory.boolValue
        else {
            throw MobilePrintError.fileMissing(title)
        }
        return candidate
    }

    private func confinedVaultInboxFileURL(rawPath: String?, title: String) throws -> URL {
        guard let rawPath, !rawPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw MobilePrintError.fileMissing(title)
        }
        let candidate = URL(fileURLWithPath: rawPath).standardizedFileURL.resolvingSymlinksInPath()
        let inboxRoot = client.vaultURL
            .appendingPathComponent("inbox", isDirectory: true)
            .standardizedFileURL
            .resolvingSymlinksInPath()
        let rootPrefix = inboxRoot.path.hasSuffix("/") ? inboxRoot.path : inboxRoot.path + "/"
        var isDirectory: ObjCBool = false
        guard candidate.path.hasPrefix(rootPrefix),
              FileManager.default.fileExists(atPath: candidate.path, isDirectory: &isDirectory),
              !isDirectory.boolValue
        else {
            throw MobilePrintError.fileMissing(title)
        }
        return candidate
    }

    private func confinedVaultFileURL(for item: MobilePrintBatchItem) throws -> URL {
        guard let rawPath = item.localFilePath, !rawPath.isEmpty else {
            throw MobilePrintError.fileMissing(item.title)
        }
        let candidate = URL(fileURLWithPath: rawPath).standardizedFileURL.resolvingSymlinksInPath()
        let vaultRoot = client.vaultURL.standardizedFileURL.resolvingSymlinksInPath()
        guard candidate.path.hasPrefix(vaultRoot.path + "/"),
              FileManager.default.fileExists(atPath: candidate.path)
        else {
            throw MobilePrintError.fileMissing(item.title)
        }
        return candidate
    }

    private func resolveCurrentAssetSourceSha256(assetId: String) async throws -> String? {
        let resolved = try await client.resolvePrintBatch(
            target: .asset(assetId: assetId, weekStartDate: nil)
        )
        return resolved.items.first(where: { $0.assetId == assetId })?.sourceSha256
    }

    private static func toFfiTarget(_ target: MobilePrintBatchTarget) throws -> FfiPrintBatchTarget {
        switch target {
        case .timetableDay(let isoDate):
            let weekday = isoWeekday(from: isoDate)
            return .timetableDay(weekDate: isoDate, weekday: weekday)
        case .timetableWeekRemaining(let weekStartDate):
            return .timetableWeekRemaining(weekDate: weekStartDate)
        case .lesson(let lessonId):
            return .lesson(lessonId: lessonId, weekStartDate: nil)
        case .assetGroup(let groupId):
            return .assetGroup(groupId: groupId, weekStartDate: nil)
        case .asset(let assetId):
            return .asset(assetId: assetId, weekStartDate: nil)
        case .localPdf(_, let title):
            throw MobilePrintError.fileMissing(title)
        case .inboxFile(_, _, let title, _):
            throw MobilePrintError.fileMissing(title)
        }
    }

    /// Converts an ISO date (`YYYY-MM-DD`) into ISO weekday `1 = Monday ... 7 = Sunday`.
    private static func isoWeekday(from isoDate: String) -> UInt8 {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .iso8601)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = "yyyy-MM-dd"
        guard let date = formatter.date(from: isoDate) else { return 1 }
        let gregorianWeekday = formatter.calendar.component(.weekday, from: date)
        // Foundation weekday: Sun=1, Mon=2, ..., Sat=7 -> ISO: Mon=1, ..., Sun=7.
        let iso = gregorianWeekday == 1 ? 7 : (gregorianWeekday - 1)
        return UInt8(clamping: iso)
    }

    private static func toPrintAssetKind(_ kind: MobileAssetKind) -> MobilePrintAssetKind? {
        switch kind {
        case .pdf: .pdf
        case .image: .image
        case .office: .office
        case .audio, .text, .other: nil
        }
    }

    public static func toMobileSettings(_ s: FfiPrintSettings) -> MobilePrintSettings {
        MobilePrintSettings(
            paperSize: s.paperSize == .a3 ? .a3 : .a4,
            paperSource: s.paperSource == .bypassTray ? .bypassTray : .auto,
            copies: Int(s.copies),
            colorMode: s.colorMode == .color ? .color : .grayscale,
            duplexMode: {
                switch s.duplexMode {
                case .oneSided: .oneSided
                case .twoSidedLongEdge: .twoSidedLongEdge
                case .twoSidedShortEdge: .twoSidedShortEdge
                }
            }(),
            pageRange: s.pageRange,
            scalingMode: s.scalingMode == .fitToPage ? .fitToPage : .actualSize,
            collate: s.collate
        )
    }

    public static func toFfiSettings(_ s: MobilePrintSettings) -> FfiPrintSettings {
        FfiPrintSettings(
            paperSize: s.paperSize == .a3 ? .a3 : .a4,
            paperSource: s.paperSource == .bypassTray ? .bypassTray : .auto,
            copies: UInt16(clamping: max(1, s.copies)),
            colorMode: s.colorMode == .color ? .color : .grayscale,
            duplexMode: {
                switch s.duplexMode {
                case .oneSided: .oneSided
                case .twoSidedLongEdge: .twoSidedLongEdge
                case .twoSidedShortEdge: .twoSidedShortEdge
                }
            }(),
            pageRange: s.normalizedPageRange,
            scalingMode: s.scalingMode == .fitToPage ? .fitToPage : .actualSize,
            collate: s.collate
        )
    }

    public static func toFfiPatch(_ p: MobilePrintSettingsPatch) -> FfiPrintSettingsPatch {
        FfiPrintSettingsPatch(
            paperSize: p.paperSize.map { $0 == .a3 ? .a3 : .a4 },
            paperSource: p.paperSource.map { $0 == .bypassTray ? .bypassTray : .auto },
            copies: p.copies.map { UInt16(clamping: max(1, $0)) },
            colorMode: p.colorMode.map { $0 == .color ? .color : .grayscale },
            duplexMode: p.duplexMode.map {
                switch $0 {
                case .oneSided: .oneSided
                case .twoSidedLongEdge: .twoSidedLongEdge
                case .twoSidedShortEdge: .twoSidedShortEdge
                }
            },
            pageRange: p.pageRange,
            scalingMode: p.scalingMode.map { $0 == .fitToPage ? .fitToPage : .actualSize },
            collate: p.collate
        )
    }

    private static func toMobilePrinterStatus(_ s: FfiPrinterStatus) -> MobilePrinterStatus {
        let state: MobilePrinterState
        switch s.state {
        case .idle: state = .idle
        case .processing: state = .processing
        case .stopped: state = .stopped
        case .unknown: state = .unknown
        }

        let trays = s.trays.enumerated().map { idx, tray -> MobilePrinterTray in
            let percent: Int?
            if let level = tray.level, let maxCap = tray.maxCapacity, level >= 0, maxCap > 0 {
                percent = min(100, max(0, Int((Double(level) / Double(maxCap)) * 100.0)))
            } else if let level = tray.level, (0 ... 100).contains(level) {
                percent = Int(level)
            } else {
                percent = nil
            }
            let levelState: MobileTrayLevel
            if let p = percent {
                if p == 0 {
                    levelState = .empty
                } else if p <= 15 {
                    levelState = .low
                } else {
                    levelState = .ok
                }
            } else if tray.level == 0 {
                levelState = .empty
            } else {
                levelState = .unknown
            }
            return MobilePrinterTray(
                id: "\(idx)-\(tray.name)",
                name: tray.name,
                media: nil,
                levelPercent: percent,
                level: levelState
            )
        }

        let markers = s.markers.enumerated().map { idx, marker -> MobilePrinterMarker in
            let percent: Int?
            if let level = marker.level, level >= 0 {
                let high = marker.highLevel ?? 100
                if high > 0 {
                    percent = min(100, max(0, Int((Double(level) / Double(high)) * 100.0)))
                } else {
                    percent = min(100, Int(level))
                }
            } else {
                percent = nil
            }
            let color = inferMarkerColor(name: marker.name, colorHex: marker.color)
            let isLow: Bool
            if let p = percent {
                let lowThreshold = Int(marker.lowLevel ?? 15)
                isLow = p <= max(10, lowThreshold)
            } else {
                isLow = false
            }
            return MobilePrinterMarker(
                id: "\(idx)-\(marker.name)",
                name: marker.name,
                color: color,
                levelPercent: percent,
                isLow: isLow
            )
        }

        return MobilePrinterStatus(
            printerId: s.printerId,
            state: state,
            reachable: s.reachable,
            acceptingJobs: s.acceptingJobs,
            stateReasons: s.stateReasons,
            alerts: s.alertDescriptions,
            trays: trays,
            markers: markers,
            queuedJobCount: Int(s.queuedJobCount),
            blockingErrors: s.blockingErrors,
            warnings: s.warnings
        )
    }

    private static func inferMarkerColor(name: String, colorHex: String?) -> MobileMarkerColor {
        let lower = name.lowercased()
        if lower.contains("black") || lower.contains("toner k") || colorHex?.lowercased() == "#000000" {
            return .black
        }
        if lower.contains("cyan") || colorHex?.lowercased() == "#00ffff" {
            return .cyan
        }
        if lower.contains("magenta") || colorHex?.lowercased() == "#ff00ff" {
            return .magenta
        }
        if lower.contains("yellow") || colorHex?.lowercased() == "#ffff00" {
            return .yellow
        }
        return .other
    }
}
