import CryptoKit
import CubbyClient
import Foundation
import os

/// Unified direct-printing coordinator powering BOTH the SwiftUI Print Batch / Settings UI and
/// embedded MCP (`McpMode::EmbeddedMobile`, `ADR-0017`).
///
/// Strictly `nonisolated` and `Sendable`:
/// - Operates directly on `FfiPrint*` / `FfiPrinter*` single-source-of-truth types (`ADR-0004`)
///   with zero mirrored Swift DTO conversion layers.
/// - Delegates Vault batch resolution, Print Profile queries, Asset default persistence, and
///   weekly Prep Step completion directly to `CubbyClient`.
/// - Isolates copier network I/O (IPP `631` status probes and TCP `9100` PJL+PDF streams) behind
///   the 2-method `DirectPrinterTransport` seam.
/// - Keeps opaque Konica Minolta `@PJL SET` auth lines strictly behind `ProvisionedPrinterStore`
///   + `KeychainStore` (hydrated only when calling `DirectPrinterTransport` or Rust MCP).
/// - Enforces ONE shared `sourceSha256` Office PDF cache staleness verification path across both
///   UI and embedded MCP without re-entering `CubbyMobileEngine`'s mutex.
public nonisolated final class MobilePrintCoordinator: MobilePrintHostCallback, Sendable {
    private static let officeFileExtensions: Set<String> = [
        "docx", "doc", "pptx", "ppt", "xlsx", "xls",
    ]

    public let client: CubbyClient
    public let printerStore: ProvisionedPrinterStore
    public let officePdfCache: OfficePdfCacheStore
    public let transport: any DirectPrinterTransport
    public let allowedLocalPdfRootURL: URL?

    public init(
        client: CubbyClient,
        printerStore: ProvisionedPrinterStore,
        officePdfCache: OfficePdfCacheStore,
        transport: (any DirectPrinterTransport)? = nil,
        allowedLocalPdfRootURL: URL? = nil
    ) {
        self.client = client
        self.printerStore = printerStore
        self.officePdfCache = officePdfCache
        self.transport = transport ?? RustDirectPrinterTransport(client: client)
        self.allowedLocalPdfRootURL = allowedLocalPdfRootURL
    }

    // MARK: - UI & PrintBatchStore API

    /// Read-only provisioned printer summaries for SwiftUI (never reads Keychain secrets).
    public func listProvisionedPrinters() async throws -> [ProvisionedPrinter] {
        try await CubbyBlockingExecutor.run {
            try self.printerStore.loadUIPrinters()
        }
    }

    /// Vault **Print Profiles** (read-only on iPhone).
    public func listPrintProfiles() async throws -> [FfiPrintProfile] {
        try await client.listPrintProfiles()
    }

    /// Resolves a UI print target into a deduplicated `FfiResolvedPrintBatch`.
    public func resolveBatch(target: MobilePrintBatchTarget) async throws -> FfiResolvedPrintBatch {
        switch target {
        case .inboxFile(let relativePath, let filePath, let rawTitle, let kind):
            guard kind == .pdf || kind == .image else {
                throw MobilePrintError.fileMissing(rawTitle)
            }
            let trimmedTitle = rawTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            let displayTitle = trimmedTitle.isEmpty ? "Print Inbox File" : trimmedTitle
            let resolvedURL = try confinedVaultInboxFileURL(
                rawPath: filePath,
                title: displayTitle
            )
            let item = FfiPrintBatchItem(
                assetId: "inbox:\(relativePath)",
                title: displayTitle,
                assetKind: kind,
                localFilePath: resolvedURL.path,
                sourceSha256: nil,
                profileId: nil,
                profileName: nil,
                effectiveSettings: .default,
                defaultSettings: .default,
                slotContexts: [],
                prepPrintState: .needsPrint,
                defaultChecked: true,
                estimatedPages: 1
            )
            return FfiResolvedPrintBatch(
                title: displayTitle,
                weekStartDate: nil,
                items: [item],
                skipped: []
            )

        case .localPdf(let filePath, let rawTitle):
            let trimmedTitle = rawTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            let displayTitle = trimmedTitle.isEmpty ? "Print Preview" : trimmedTitle
            let resolvedURL = try confinedLocalPreviewPdfURL(
                rawPath: filePath,
                title: displayTitle
            )
            let item = FfiPrintBatchItem(
                assetId: "local-preview:\(resolvedURL.lastPathComponent)",
                title: displayTitle,
                assetKind: .pdf,
                localFilePath: resolvedURL.path,
                sourceSha256: nil,
                profileId: nil,
                profileName: nil,
                effectiveSettings: .default,
                defaultSettings: .default,
                slotContexts: [],
                prepPrintState: .needsPrint,
                defaultChecked: true,
                estimatedPages: 1
            )
            return FfiResolvedPrintBatch(
                title: displayTitle,
                weekStartDate: nil,
                items: [item],
                skipped: []
            )

        case .timetableDay(let isoDate):
            let weekday = Self.isoWeekday(from: isoDate)
            return try await client.resolvePrintBatch(
                target: .timetableDay(weekDate: isoDate, weekday: weekday)
            )

        case .timetableWeekRemaining(let weekStartDate):
            return try await client.resolvePrintBatch(
                target: .timetableWeekRemaining(weekDate: weekStartDate)
            )

        case .lesson(let lessonId):
            return try await client.resolvePrintBatch(
                target: .lesson(lessonId: lessonId, weekStartDate: nil)
            )

        case .assetGroup(let groupId):
            return try await client.resolvePrintBatch(
                target: .assetGroup(groupId: groupId, weekStartDate: nil)
            )

        case .asset(let assetId):
            return try await client.resolvePrintBatch(
                target: .asset(assetId: assetId, weekStartDate: nil)
            )
        }
    }

    /// Queries live unauthenticated IPP `631` status via `DirectPrinterTransport`. Never throws.
    public func queryPrinterStatus(printerId: String) async -> FfiPrinterStatus {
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
            return try await transport.queryStatus(printer: printer, timeoutMs: 3_000)
        } catch {
            return .unreachable(printerId: printerId, message: error.localizedDescription)
        }
    }

    /// Single shared Office PDF cache verifier used by BOTH the SwiftUI Print Batch UI and
    /// embedded MCP (`MobilePrintHostCallback.resolveCachedOfficePdf(assetId:)`).
    ///
    /// Always checks `sourceSha256` against the live Vault Office file (`assets/<assetId>/`) so
    /// stale or orphaned cached PDFs are rejected identically across both paths.
    public func verifiedCachedOfficePdfURL(
        assetId: String,
        expectedSourceSha256: String? = nil
    ) -> URL? {
        let resolvedSha: String
        if let provided = expectedSourceSha256?.trimmingCharacters(in: .whitespacesAndNewlines),
           !provided.isEmpty
        {
            resolvedSha = provided
        } else if let computed = computeVaultOfficeAssetSha256(assetId: assetId) {
            resolvedSha = computed
        } else {
            return nil
        }

        return officePdfCache.cachedPdfURL(
            assetId: assetId,
            expectedSourceSha256: resolvedSha
        )
    }

    /// Async wrapper for UI callers so disk I/O and SHA-256 verification never run on `MainActor`
    /// or Swift's cooperative pool.
    public func cachedOfficePdfURL(
        assetId: String,
        expectedSourceSha256: String? = nil
    ) async -> URL? {
        (try? await CubbyBlockingExecutor.run {
            self.verifiedCachedOfficePdfURL(
                assetId: assetId,
                expectedSourceSha256: expectedSourceSha256
            )
        }) ?? nil
    }

    /// Resolves the printable source file for an item with strict target-based path confinement.
    public func prepareSource(
        for item: FfiPrintBatchItem,
        target: MobilePrintBatchTarget
    ) async throws -> MobilePrintSourceDocument {
        switch target {
        case .localPdf:
            let url = try confinedLocalPreviewPdfURL(
                rawPath: item.localFilePath,
                title: item.title
            )
            return MobilePrintSourceDocument(url: url, format: .pdf)

        case .inboxFile:
            let url = try confinedVaultInboxFileURL(
                rawPath: item.localFilePath,
                title: item.title
            )
            switch item.assetKind {
            case .pdf:
                return MobilePrintSourceDocument(url: url, format: .pdf)
            case .image:
                return MobilePrintSourceDocument(url: url, format: .image)
            default:
                throw MobilePrintError.fileMissing(item.title)
            }

        case .timetableDay, .timetableWeekRemaining, .lesson, .assetGroup, .asset:
            switch item.assetKind {
            case .office:
                guard let url = await cachedOfficePdfURL(
                    assetId: item.assetId,
                    expectedSourceSha256: item.sourceSha256
                ) else {
                    throw MobilePrintError.officePdfNotCached(item.title)
                }
                return MobilePrintSourceDocument(url: url, format: .pdf)

            case .pdf:
                let url = try confinedVaultFileURL(
                    rawPath: item.localFilePath,
                    title: item.title
                )
                return MobilePrintSourceDocument(url: url, format: .pdf)

            case .image:
                let url = try confinedVaultFileURL(
                    rawPath: item.localFilePath,
                    title: item.title
                )
                return MobilePrintSourceDocument(url: url, format: .image)

            case .audio, .text, .other:
                throw MobilePrintError.fileMissing(item.title)
            }
        }
    }

    /// Hydrates the printer's opaque Keychain auth lines and submits `job` via `DirectPrinterTransport`.
    public func submitPreparedJob(
        _ job: MobilePreparedPrintJob,
        printerId: String,
        cancellation: CubbySyncCancellation
    ) async throws -> FfiDirectJobSubmission {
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

        let normalizedSettings = job.settings.updating(
            copies: max(1, Int(job.settings.copies)),
            pageRange: .some(job.settings.normalizedPageRange)
        )

        do {
            return try await transport.submitJob(
                printer: printer,
                jobName: job.title,
                settings: normalizedSettings,
                pdfBytes: job.pdfData,
                timeoutMs: 15_000
            )
        } catch let printError as MobilePrintError {
            throw printError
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

    /// Persists per-Asset overrides (and the linked Print Profile) into the Vault.
    public func saveAssetPrintDefaults(
        assetId: String,
        profileId: String?,
        overrides: FfiPrintSettingsPatch
    ) async throws {
        _ = try await client.updateAssetPrintDefaults(
            assetId: assetId,
            profileId: profileId,
            overrides: overrides
        )
    }

    /// Marks the weekly `print` Prep Step complete for `assetIds`; returns how many were updated.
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
        verifiedCachedOfficePdfURL(assetId: assetId)?.path
    }

    public func preparePdfForPrint(
        sourcePath: String,
        assetKind: MobileAssetKind,
        settings: FfiPrintSettings
    ) throws -> Data {
        let url = URL(fileURLWithPath: sourcePath)
        let format: MobilePrintSourceDocument.Format = assetKind == .image ? .image : .pdf
        let source = MobilePrintSourceDocument(url: url, format: format)
        do {
            let prepared = try MobilePdfPrintPreparer.prepareJob(
                source: source,
                settings: settings,
                itemId: url.lastPathComponent,
                assetId: url.lastPathComponent,
                title: url.deletingPathExtension().lastPathComponent
            )
            return prepared.pdfData
        } catch {
            throw CubbyFfiError.Validation(message: error.localizedDescription)
        }
    }

    // MARK: - Path Confinement & Office SHA-256 Verification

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

    private func confinedVaultFileURL(rawPath: String, title: String) throws -> URL {
        guard !rawPath.isEmpty else {
            throw MobilePrintError.fileMissing(title)
        }
        let candidate = URL(fileURLWithPath: rawPath).standardizedFileURL.resolvingSymlinksInPath()
        let vaultRoot = client.vaultURL.standardizedFileURL.resolvingSymlinksInPath()
        let rootPrefix = vaultRoot.path.hasSuffix("/") ? vaultRoot.path : vaultRoot.path + "/"
        var isDirectory: ObjCBool = false
        guard candidate.path.hasPrefix(rootPrefix),
              FileManager.default.fileExists(atPath: candidate.path, isDirectory: &isDirectory),
              !isDirectory.boolValue
        else {
            throw MobilePrintError.fileMissing(title)
        }
        return candidate
    }

    /// Computes the live lowercase 64-character SHA-256 hex digest of an Office Asset's source
    /// file in `<vault>/assets/<assetId>/` directly on disk (lock-free, matching Rust's
    /// `compute_file_sha256` without re-entering `CubbyMobileEngine`'s mutex).
    private func computeVaultOfficeAssetSha256(assetId: String) -> String? {
        guard !assetId.isEmpty,
              !assetId.contains("/"),
              !assetId.contains("\\"),
              assetId != ".",
              assetId != ".."
        else {
            return nil
        }

        let assetsRoot = client.vaultURL
            .appendingPathComponent("assets", isDirectory: true)
            .standardizedFileURL
            .resolvingSymlinksInPath()
        let assetDir = assetsRoot
            .appendingPathComponent(assetId, isDirectory: true)
            .standardizedFileURL
            .resolvingSymlinksInPath()
        let assetsPrefix = assetsRoot.path.hasSuffix("/") ? assetsRoot.path : assetsRoot.path + "/"
        guard assetDir.path.hasPrefix(assetsPrefix) else {
            return nil
        }

        guard let children = try? FileManager.default.contentsOfDirectory(
            at: assetDir,
            includingPropertiesForKeys: [.isRegularFileKey],
            options: [.skipsHiddenFiles]
        ) else {
            return nil
        }

        let dirPrefix = assetDir.path.hasSuffix("/") ? assetDir.path : assetDir.path + "/"
        guard let officeFile = children.first(where: { url in
            let canonical = url.standardizedFileURL.resolvingSymlinksInPath()
            guard canonical.path.hasPrefix(dirPrefix),
                  Self.officeFileExtensions.contains(canonical.pathExtension.lowercased()),
                  let values = try? canonical.resourceValues(forKeys: [.isRegularFileKey]),
                  values.isRegularFile == true
            else {
                return false
            }
            return true
        }) else {
            return nil
        }

        return Self.streamingFileSha256Hex(at: officeFile.standardizedFileURL.resolvingSymlinksInPath())
    }

    private static func streamingFileSha256Hex(at url: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: url) else {
            return nil
        }
        defer { try? handle.close() }

        var hasher = SHA256()
        do {
            while let chunk = try handle.read(upToCount: 64 * 1024), !chunk.isEmpty {
                hasher.update(data: chunk)
            }
        } catch {
            return nil
        }
        let digest = hasher.finalize()
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    private static func isoWeekday(from isoDate: String) -> UInt8 {
        guard let parsed = CubbyISODate.parse(isoDate) else { return 1 }
        return UInt8(clamping: CubbyISODate.isoWeekday(
            year: parsed.year,
            month: parsed.month,
            day: parsed.day
        ))
    }
}
