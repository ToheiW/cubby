import CubbyCoreFFI
import CubbyShareStaging
import Foundation
import os

/// Non-secret provisioned printer metadata stored in `PrivateVaultStorage.provisionedPrintersMetadataURL`
/// (outside `CubbyVault/` and outside any App Group). Never carries `pjlAuthLines`.
public struct StoredProvisionedPrinterMetadata: Codable, Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let host: String
    public let rawPort: UInt16
    public let ippUri: String?
    public let driverDialect: String
    public let isDefault: Bool
    public let maxCopiesPerItem: UInt16
    public let maxTotalSheetsPerBatch: UInt32
    public let authStatus: PrinterAuthStatus
    public let authSummary: String

    public init(
        id: String,
        name: String,
        host: String,
        rawPort: UInt16,
        ippUri: String?,
        driverDialect: String,
        isDefault: Bool,
        maxCopiesPerItem: UInt16,
        maxTotalSheetsPerBatch: UInt32,
        authStatus: PrinterAuthStatus,
        authSummary: String
    ) {
        self.id = id
        self.name = name
        self.host = host
        self.rawPort = rawPort
        self.ippUri = ippUri
        self.driverDialect = driverDialect
        self.isDefault = isDefault
        self.maxCopiesPerItem = maxCopiesPerItem
        self.maxTotalSheetsPerBatch = maxTotalSheetsPerBatch
        self.authStatus = authStatus
        self.authSummary = authSummary
    }

    public var uiPrinter: ProvisionedPrinter {
        ProvisionedPrinter(
            id: id,
            name: name,
            host: host,
            isDefault: isDefault,
            authStatus: authStatus,
            supportsIppStatus: !(ippUri?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true),
            maxCopiesPerItem: Int(maxCopiesPerItem),
            maxTotalSheetsPerBatch: Int(maxTotalSheetsPerBatch)
        )
    }

    public func toFfiPrinter(pjlAuthLines: [String]) -> FfiProvisionedPrinter {
        let dialect: FfiDriverDialect = driverDialect == "genericCups"
            ? .genericCups
            : .konicaMinoltaC458
        let ffiAuthStatus: FfiPrinterAuthStatus
        switch authStatus {
        case .ready: ffiAuthStatus = .ready
        case .missingPreset: ffiAuthStatus = .missingPreset
        case .incompleteCredentials: ffiAuthStatus = .incompleteCredentials
        case .notRequired: ffiAuthStatus = .notRequired
        }
        return FfiProvisionedPrinter(
            id: id,
            name: name,
            host: host,
            rawPort: rawPort,
            ippUri: ippUri,
            driverDialect: dialect,
            isDefault: isDefault,
            maxCopiesPerItem: maxCopiesPerItem,
            maxTotalSheetsPerBatch: maxTotalSheetsPerBatch,
            authStatus: ffiAuthStatus,
            authSummary: authSummary,
            pjlAuthLines: pjlAuthLines
        )
    }
}

private struct StoredProvisionedPrinterBundle: Codable, Sendable {
    let schemaVersion: UInt32
    let provisionedAt: String
    let printers: [StoredProvisionedPrinterMetadata]
}

/// Manages MacBook-provisioned printer metadata (out-of-Vault JSON in `CubbyLocal/`) paired with
/// opaque Konica Minolta `@PJL SET` auth lines stored exclusively in `KeychainStore` (`ADR-0017`).
///
/// Every sync replaces the provisioned set wholesale so removed printers and revoked credentials
/// never linger on the iPhone.
public struct ProvisionedPrinterStore: Sendable {
    public let metadataURL: URL
    public let keychainStore: any KeychainStore

    public init(metadataURL: URL, keychainStore: any KeychainStore) {
        self.metadataURL = metadataURL
        self.keychainStore = keychainStore
    }

    public init(storage: PrivateVaultStorage, keychainStore: any KeychainStore) {
        self.metadataURL = storage.provisionedPrintersMetadataURL
        self.keychainStore = keychainStore
    }

    /// Wholesale-replaces non-secret printer metadata on disk AND opaque PJL auth lines in Keychain.
    public func replaceAll(from payload: FfiPrintProvisioningPayload) throws {
        var metadataList: [StoredProvisionedPrinterMetadata] = []
        var authByPrinterId: [String: [String]] = [:]

        for printer in payload.printers {
            let status: PrinterAuthStatus
            switch printer.authStatus {
            case .ready: status = .ready
            case .missingPreset: status = .missingPreset
            case .incompleteCredentials: status = .incompleteCredentials
            case .notRequired: status = .notRequired
            }
            let dialect = printer.driverDialect == .genericCups
                ? "genericCups"
                : "konicaMinoltaC458"

            metadataList.append(
                StoredProvisionedPrinterMetadata(
                    id: printer.id,
                    name: printer.name,
                    host: printer.host,
                    rawPort: printer.rawPort,
                    ippUri: printer.ippUri,
                    driverDialect: dialect,
                    isDefault: printer.isDefault,
                    maxCopiesPerItem: printer.maxCopiesPerItem,
                    maxTotalSheetsPerBatch: printer.maxTotalSheetsPerBatch,
                    authStatus: status,
                    authSummary: printer.authSummary
                )
            )
            if !printer.pjlAuthLines.isEmpty {
                authByPrinterId[printer.id] = printer.pjlAuthLines
            }
        }

        // Write Keychain secrets first (wholesale replace).
        if authByPrinterId.isEmpty {
            try keychainStore.deleteProvisionedPrinterAuth()
        } else {
            try keychainStore.writeProvisionedPrinterAuth(authByPrinterId)
        }

        // Write non-secret metadata atomically outside the Vault.
        let bundle = StoredProvisionedPrinterBundle(
            schemaVersion: payload.schemaVersion,
            provisionedAt: payload.provisionedAt,
            printers: metadataList
        )
        let parentDir = metadataURL.deletingLastPathComponent()
        try FileManager.default.createDirectory(
            at: parentDir,
            withIntermediateDirectories: true
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(bundle)
        try data.write(to: metadataURL, options: [.atomic])

        CubbyLog.printing.info(
            "Replaced provisioned printers count=\(metadataList.count, privacy: .public) authCount=\(authByPrinterId.count, privacy: .public)"
        )
    }

    /// Removes all provisioned printer metadata and Keychain auth (e.g. on Unpair & Switch Vault).
    public func clearAll() throws {
        try keychainStore.deleteProvisionedPrinterAuth()
        if FileManager.default.fileExists(atPath: metadataURL.path) {
            try FileManager.default.removeItem(at: metadataURL)
        }
        CubbyLog.printing.info("Cleared provisioned printers and Keychain auth")
    }

    /// Loads non-secret printer metadata for UI display (never touches Keychain).
    public func loadMetadata() throws -> [StoredProvisionedPrinterMetadata] {
        guard FileManager.default.fileExists(atPath: metadataURL.path) else {
            return []
        }
        let data = try Data(contentsOf: metadataURL)
        let bundle = try JSONDecoder().decode(StoredProvisionedPrinterBundle.self, from: data)
        return bundle.printers
    }

    /// Loads read-only `ProvisionedPrinter` summaries for SwiftUI (never carries secrets).
    public func loadUIPrinters() throws -> [ProvisionedPrinter] {
        try loadMetadata().map(\.uiPrinter)
    }

    /// Loads full `FfiProvisionedPrinter` records hydrated with opaque `@PJL SET` auth lines from
    /// Keychain for Rust direct IPP/TCP 9100 execution.
    public func loadFfiPrintersWithAuth() throws -> [FfiProvisionedPrinter] {
        let metadata = try loadMetadata()
        let authByPrinterId = (try? keychainStore.readProvisionedPrinterAuth()) ?? [:]
        return metadata.map { item in
            item.toFfiPrinter(pjlAuthLines: authByPrinterId[item.id] ?? [])
        }
    }
}

/// Reads the bounded out-of-Vault Office PDF cache manifest written by Rust `PeerSyncClient`
/// and resolves verified cached PDF URLs for Office Assets (`ADR-0017`).
public struct OfficePdfCacheStore: Sendable {
    public struct CachedEntry: Codable, Equatable, Hashable, Sendable {
        public let assetId: String
        public let sourceSha256: String
        public let pdfSha256: String
        public let pdfSizeBytes: UInt64
        public let convertedAt: String
        public let localPdfPath: String
    }

    public let cacheDirectoryURL: URL

    public init(cacheDirectoryURL: URL) {
        self.cacheDirectoryURL = cacheDirectoryURL
    }

    public init(storage: PrivateVaultStorage) {
        self.cacheDirectoryURL = storage.officePrintPdfCacheDirectoryURL
    }

    public var manifestURL: URL {
        cacheDirectoryURL.appendingPathComponent("manifest.json", isDirectory: false)
    }

    public func loadManifestEntries() -> [CachedEntry] {
        guard FileManager.default.fileExists(atPath: manifestURL.path),
              let data = try? Data(contentsOf: manifestURL),
              let entries = try? JSONDecoder().decode([CachedEntry].self, from: data)
        else {
            return []
        }
        return entries
    }

    /// Resolves a verified cached Office PDF URL for `assetId`. When `expectedSourceSha256` is
    /// provided, rejects stale entries whose `sourceSha256` does not match the current Asset hash.
    public func cachedPdfURL(
        assetId: String,
        expectedSourceSha256: String? = nil
    ) -> URL? {
        guard let entry = loadManifestEntries().first(where: { $0.assetId == assetId }) else {
            return nil
        }
        if let expected = expectedSourceSha256?.trimmingCharacters(in: .whitespacesAndNewlines),
           !expected.isEmpty,
           entry.sourceSha256.caseInsensitiveCompare(expected) != .orderedSame
        {
            return nil
        }

        let candidate = cacheDirectoryURL
            .appendingPathComponent("\(assetId).pdf", isDirectory: false)
            .standardizedFileURL
        let rootStd = cacheDirectoryURL.standardizedFileURL
        guard candidate.path.hasPrefix(rootStd.path + "/") else {
            return nil
        }
        guard let attrs = try? FileManager.default.attributesOfItem(atPath: candidate.path),
              (attrs[.type] as? FileAttributeType) == .typeRegular
        else {
            return nil
        }
        return candidate
    }

    /// Clears the entire out-of-Vault Office PDF cache (e.g. on Unpair & Switch Vault).
    public func clearAll() {
        if FileManager.default.fileExists(atPath: cacheDirectoryURL.path) {
            try? FileManager.default.removeItem(at: cacheDirectoryURL)
        }
    }
}
