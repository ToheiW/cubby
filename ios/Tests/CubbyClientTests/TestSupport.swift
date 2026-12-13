import CubbyClient
import Foundation
import os

/// Isolated per-test temporary directory helper keeping parallel Swift Testing suites completely
/// independent.
struct TestTempDirectory: Sendable {
    let url: URL

    init(prefix: String = "cubby-test") throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(prefix)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        self.url = dir
    }

    func cleanup() {
        try? FileManager.default.removeItem(at: url)
    }
}

/// Thread-safe in-memory `KeychainStore` test double (thin OS port stub only — Vault/domain logic
/// is always backed by the real `CubbyCore.xcframework`).
final class InMemoryKeychainStore: KeychainStore {
    private struct Storage: Sendable {
        var geminiAPIKey: String?
        var pairedMacCredentials: PairedMacCredentials?
        var provisionedPrinterAuth: [String: [String]] = [:]
    }

    private let storage = OSAllocatedUnfairLock(initialState: Storage())

    func readGeminiAPIKey() throws -> String? {
        storage.withLock { $0.geminiAPIKey }
    }

    func writeGeminiAPIKey(_ apiKey: String) throws {
        storage.withLock { $0.geminiAPIKey = apiKey }
    }

    func deleteGeminiAPIKey() throws {
        storage.withLock { $0.geminiAPIKey = nil }
    }

    func readPairedMacCredentials() throws -> PairedMacCredentials? {
        storage.withLock { $0.pairedMacCredentials }
    }

    func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws {
        storage.withLock { $0.pairedMacCredentials = credentials }
    }

    func deletePairedMacCredentials() throws {
        storage.withLock { $0.pairedMacCredentials = nil }
    }

    func readProvisionedPrinterAuth() throws -> [String: [String]] {
        storage.withLock { $0.provisionedPrinterAuth }
    }

    func writeProvisionedPrinterAuth(_ authByPrinterId: [String: [String]]) throws {
        storage.withLock { $0.provisionedPrinterAuth = authByPrinterId }
    }

    func deleteProvisionedPrinterAuth() throws {
        storage.withLock { $0.provisionedPrinterAuth = [:] }
    }
}
