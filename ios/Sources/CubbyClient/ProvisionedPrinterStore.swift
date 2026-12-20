import CubbyCoreFFI
import CubbyShareStaging
import Foundation
import os

/// Read-only view of a printer provisioned from the paired MacBook. Never carries opaque
/// `@PJL SET` auth lines (`ADR-0017`).
public struct ProvisionedPrinter: Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let host: String
    public let isDefault: Bool
    public let authStatus: FfiPrinterAuthStatus
    /// `false` for printers without IPP telemetry (preflight is skipped, never blocking).
    public let supportsIppStatus: Bool
    public let maxCopiesPerItem: Int
    public let maxTotalSheetsPerBatch: Int

    public init(
        id: String,
        name: String,
        host: String,
        isDefault: Bool,
        authStatus: FfiPrinterAuthStatus,
        supportsIppStatus: Bool = true,
        maxCopiesPerItem: Int = 100,
        maxTotalSheetsPerBatch: Int = 500
    ) {
        self.id = id
        self.name = name
        self.host = host
        self.isDefault = isDefault
        self.authStatus = authStatus
        self.supportsIppStatus = supportsIppStatus
        self.maxCopiesPerItem = maxCopiesPerItem
        self.maxTotalSheetsPerBatch = maxTotalSheetsPerBatch
    }
}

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
    public let authStatus: FfiPrinterAuthStatus
    public let authSummary: String

    private enum CodingKeys: String, CodingKey {
        case id, name, host, rawPort, ippUri, driverDialect, isDefault
        case maxCopiesPerItem, maxTotalSheetsPerBatch, authStatus, authSummary
    }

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
        authStatus: FfiPrinterAuthStatus,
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

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decode(String.self, forKey: .name)
        host = try container.decode(String.self, forKey: .host)
        rawPort = try container.decode(UInt16.self, forKey: .rawPort)
        ippUri = try container.decodeIfPresent(String.self, forKey: .ippUri)
        driverDialect = try container.decode(String.self, forKey: .driverDialect)
        isDefault = try container.decode(Bool.self, forKey: .isDefault)
        maxCopiesPerItem = try container.decode(UInt16.self, forKey: .maxCopiesPerItem)
        maxTotalSheetsPerBatch = try container.decode(UInt32.self, forKey: .maxTotalSheetsPerBatch)
        let rawStatus = try container.decode(String.self, forKey: .authStatus)
        authStatus = Self.decodeAuthStatus(rawStatus)
        authSummary = try container.decode(String.self, forKey: .authSummary)
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(id, forKey: .id)
        try container.encode(name, forKey: .name)
        try container.encode(host, forKey: .host)
        try container.encode(rawPort, forKey: .rawPort)
        try container.encodeIfPresent(ippUri, forKey: .ippUri)
        try container.encode(driverDialect, forKey: .driverDialect)
        try container.encode(isDefault, forKey: .isDefault)
        try container.encode(maxCopiesPerItem, forKey: .maxCopiesPerItem)
        try container.encode(maxTotalSheetsPerBatch, forKey: .maxTotalSheetsPerBatch)
        try container.encode(Self.encodeAuthStatus(authStatus), forKey: .authStatus)
        try container.encode(authSummary, forKey: .authSummary)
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
            authStatus: authStatus,
            authSummary: authSummary,
            pjlAuthLines: pjlAuthLines
        )
    }

    private static func encodeAuthStatus(_ status: FfiPrinterAuthStatus) -> String {
        switch status {
        case .ready: "ready"
        case .missingPreset: "missingPreset"
        case .incompleteCredentials: "incompleteCredentials"
        case .notRequired: "notRequired"
        }
    }

    private static func decodeAuthStatus(_ raw: String) -> FfiPrinterAuthStatus {
        switch raw {
        case "ready": .ready
        case "missingPreset": .missingPreset
        case "incompleteCredentials": .incompleteCredentials
        case "notRequired": .notRequired
        default: .missingPreset
        }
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
                    authStatus: printer.authStatus,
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

        public init(
            assetId: String,
            sourceSha256: String,
            pdfSha256: String,
            pdfSizeBytes: UInt64,
            convertedAt: String,
            localPdfPath: String
        ) {
            self.assetId = assetId
            self.sourceSha256 = sourceSha256
            self.pdfSha256 = pdfSha256
            self.pdfSizeBytes = pdfSizeBytes
            self.convertedAt = convertedAt
            self.localPdfPath = localPdfPath
        }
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
