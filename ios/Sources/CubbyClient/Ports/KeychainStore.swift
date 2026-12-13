import CubbyShareStaging
import Foundation
import os
import Security

/// Paired MacBook credentials persisted exclusively in `CubbyApp`'s unshared Keychain
/// (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, never in `vault.db` or `UserDefaults`).
public struct PairedMacCredentials: Codable, Equatable, Hashable, Sendable {
    public let vaultId: String
    public let deviceId: String
    public let peerDeviceId: String
    public let peerName: String
    public let certFingerprint: String
    public let bearerToken: String
    public let lastKnownHost: String?
    public let lastKnownPort: UInt16?

    public init(
        vaultId: String,
        deviceId: String,
        peerDeviceId: String,
        peerName: String,
        certFingerprint: String,
        bearerToken: String,
        lastKnownHost: String? = nil,
        lastKnownPort: UInt16? = nil
    ) {
        self.vaultId = vaultId
        self.deviceId = deviceId
        self.peerDeviceId = peerDeviceId
        self.peerName = peerName
        self.certFingerprint = certFingerprint
        self.bearerToken = bearerToken
        self.lastKnownHost = lastKnownHost
        self.lastKnownPort = lastKnownPort
    }
}

public enum KeychainError: Error, Equatable, Hashable, Sendable, LocalizedError {
    case unexpectedStatus(Int32)
    case encodingFailed
    case decodingFailed

    public var errorDescription: String? {
        switch self {
        case .unexpectedStatus(let status):
            return "Keychain operation failed with OSStatus \(status)."
        case .encodingFailed:
            return "Failed to encode secret for Keychain storage."
        case .decodingFailed:
            return "Failed to decode secret from Keychain storage."
        }
    }
}

/// Thin `Sendable` OS port for secret persistence (`ADR-0004`, `ADR-0016`, `ADR-0017`).
///
/// Only `CubbyApp` holds secrets; `CubbyShareExtension` never accesses Keychain items.
public protocol KeychainStore: Sendable {
    func readGeminiAPIKey() throws -> String?
    func writeGeminiAPIKey(_ apiKey: String) throws
    func deleteGeminiAPIKey() throws

    func readPairedMacCredentials() throws -> PairedMacCredentials?
    func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws
    func deletePairedMacCredentials() throws

    /// Reads opaque Konica Minolta `@PJL SET` auth lines keyed by provisioned printer ID.
    func readProvisionedPrinterAuth() throws -> [String: [String]]
    /// Atomically replaces all provisioned printer auth lines in private Keychain.
    func writeProvisionedPrinterAuth(_ authByPrinterId: [String: [String]]) throws
    /// Removes all provisioned printer auth lines from private Keychain (e.g. on Unpair).
    func deleteProvisionedPrinterAuth() throws
}

public extension KeychainStore {
    func readProvisionedPrinterAuth() throws -> [String: [String]] { [:] }
    func writeProvisionedPrinterAuth(_ authByPrinterId: [String: [String]]) throws {}
    func deleteProvisionedPrinterAuth() throws {}
}

/// Live Apple Security framework Keychain adapter.
///
/// Stores items strictly with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` and explicitly
/// omits `kSecAttrAccessGroup` so secrets remain unshared with `CubbyShareExtension`.
public struct SecurityKeychainStore: KeychainStore, Sendable {
    public static let defaultService = "com.cubby.lessonvault.keychain"
    public static let geminiAPIKeyAccount = "gemini-api-key"
    public static let pairedMacCredentialsAccount = "paired-mac-credentials"
    public static let provisionedPrinterAuthAccount = "provisioned-printer-pjl-auth"

    public let service: String

    public init(service: String = Self.defaultService) {
        self.service = service
    }

    public func readGeminiAPIKey() throws -> String? {
        guard let data = try readData(account: Self.geminiAPIKeyAccount) else {
            return nil
        }
        guard let value = String(data: data, encoding: .utf8) else {
            throw KeychainError.decodingFailed
        }
        return value
    }

    public func writeGeminiAPIKey(_ apiKey: String) throws {
        guard let data = apiKey.data(using: .utf8) else {
            throw KeychainError.encodingFailed
        }
        try writeData(data, account: Self.geminiAPIKeyAccount)
        CubbyLog.keychain.info("Updated Gemini API key in private Keychain")
    }

    public func deleteGeminiAPIKey() throws {
        try deleteData(account: Self.geminiAPIKeyAccount)
        CubbyLog.keychain.info("Deleted Gemini API key from private Keychain")
    }

    public func readPairedMacCredentials() throws -> PairedMacCredentials? {
        guard let data = try readData(account: Self.pairedMacCredentialsAccount) else {
            return nil
        }
        do {
            return try JSONDecoder().decode(PairedMacCredentials.self, from: data)
        } catch {
            CubbyLog.keychain.error(
                "Failed decoding paired Mac credentials: \(error.localizedDescription, privacy: .public)"
            )
            throw KeychainError.decodingFailed
        }
    }

    public func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws {
        let data: Data
        do {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.sortedKeys]
            data = try encoder.encode(credentials)
        } catch {
            throw KeychainError.encodingFailed
        }
        try writeData(data, account: Self.pairedMacCredentialsAccount)
        CubbyLog.keychain.info(
            "Stored paired Mac credentials peer=\(credentials.peerName, privacy: .private)"
        )
    }

    public func deletePairedMacCredentials() throws {
        try deleteData(account: Self.pairedMacCredentialsAccount)
        CubbyLog.keychain.info("Deleted paired Mac credentials from private Keychain")
    }

    public func readProvisionedPrinterAuth() throws -> [String: [String]] {
        guard let data = try readData(account: Self.provisionedPrinterAuthAccount) else {
            return [:]
        }
        do {
            return try JSONDecoder().decode([String: [String]].self, from: data)
        } catch {
            CubbyLog.keychain.error(
                "Failed decoding provisioned printer auth bundle: \(error.localizedDescription, privacy: .public)"
            )
            throw KeychainError.decodingFailed
        }
    }

    public func writeProvisionedPrinterAuth(_ authByPrinterId: [String: [String]]) throws {
        let data: Data
        do {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.sortedKeys]
            data = try encoder.encode(authByPrinterId)
        } catch {
            throw KeychainError.encodingFailed
        }
        try writeData(data, account: Self.provisionedPrinterAuthAccount)
        CubbyLog.keychain.info(
            "Replaced provisioned printer auth in private Keychain printerCount=\(authByPrinterId.count, privacy: .public)"
        )
    }

    public func deleteProvisionedPrinterAuth() throws {
        try deleteData(account: Self.provisionedPrinterAuthAccount)
        CubbyLog.keychain.info("Deleted provisioned printer auth from private Keychain")
    }

    // MARK: - Query Builders (internal/public for deterministic verification)

    /// Base lookup query explicitly omitting `kSecAttrAccessGroup` so items stay private to
    /// `CubbyApp` and inaccessible to `CubbyShareExtension`.
    public func makeBaseQuery(account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    /// Add-item query enforcing `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` with no shared
    /// Keychain access group.
    public func makeAddQuery(account: String, data: Data) -> [String: Any] {
        var query = makeBaseQuery(account: account)
        query[kSecValueData as String] = data
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return query
    }

    private func readData(account: String) throws -> Data? {
        var query = makeBaseQuery(account: account)
        query[kSecReturnData as String] = kCFBooleanTrue
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound {
            return nil
        }
        guard status == errSecSuccess else {
            CubbyLog.keychain.error(
                "Keychain read failed account=\(account, privacy: .public) status=\(status, privacy: .public)"
            )
            throw KeychainError.unexpectedStatus(status)
        }
        guard let data = item as? Data else {
            throw KeychainError.decodingFailed
        }
        return data
    }

    private func writeData(_ data: Data, account: String) throws {
        let baseQuery = makeBaseQuery(account: account)
        let updateAttributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]

        let updateStatus = SecItemUpdate(
            baseQuery as CFDictionary,
            updateAttributes as CFDictionary
        )
        if updateStatus == errSecSuccess {
            return
        }

        if updateStatus == errSecItemNotFound {
            let addStatus = SecItemAdd(makeAddQuery(account: account, data: data) as CFDictionary, nil)
            if addStatus == errSecSuccess {
                return
            }
            // Retry update once if a concurrent writer created the item between update and add.
            if addStatus == errSecDuplicateItem {
                let retryStatus = SecItemUpdate(
                    baseQuery as CFDictionary,
                    updateAttributes as CFDictionary
                )
                guard retryStatus == errSecSuccess else {
                    CubbyLog.keychain.error(
                        "Keychain retry update failed account=\(account, privacy: .public) status=\(retryStatus, privacy: .public)"
                    )
                    throw KeychainError.unexpectedStatus(retryStatus)
                }
                return
            }
            CubbyLog.keychain.error(
                "Keychain add failed account=\(account, privacy: .public) status=\(addStatus, privacy: .public)"
            )
            throw KeychainError.unexpectedStatus(addStatus)
        }

        CubbyLog.keychain.error(
            "Keychain update failed account=\(account, privacy: .public) status=\(updateStatus, privacy: .public)"
        )
        throw KeychainError.unexpectedStatus(updateStatus)
    }

    private func deleteData(account: String) throws {
        let status = SecItemDelete(makeBaseQuery(account: account) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            CubbyLog.keychain.error(
                "Keychain delete failed account=\(account, privacy: .public) status=\(status, privacy: .public)"
            )
            throw KeychainError.unexpectedStatus(status)
        }
    }
}
