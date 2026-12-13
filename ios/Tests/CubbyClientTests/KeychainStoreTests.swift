import CubbyClient
import Foundation
import Security
import Testing

@Suite("KeychainStore Port & Security Attributes")
struct KeychainStoreTests {
    @Test func `keychain stub supports independent Gemini key and paired Mac credential lifecycle`() throws {
        let store = InMemoryKeychainStore()

        #expect(try store.readGeminiAPIKey() == nil)
        #expect(try store.readPairedMacCredentials() == nil)

        try store.writeGeminiAPIKey("AIza-test-key-1")
        #expect(try store.readGeminiAPIKey() == "AIza-test-key-1")

        let creds = PairedMacCredentials(
            vaultId: "vault-123",
            deviceId: "iphone-abc",
            peerDeviceId: "macbook-xyz",
            peerName: "Scott's MacBook Air",
            certFingerprint: "sha256:abcdef0123456789",
            bearerToken: "secret-256-bit-token",
            lastKnownHost: "192.168.1.42",
            lastKnownPort: 44123
        )
        try store.writePairedMacCredentials(creds)
        #expect(try store.readPairedMacCredentials() == creds)

        // Deleting paired Mac credentials must not delete the teacher's Gemini API key.
        try store.deletePairedMacCredentials()
        #expect(try store.readPairedMacCredentials() == nil)
        #expect(try store.readGeminiAPIKey() == "AIza-test-key-1")

        try store.deleteGeminiAPIKey()
        #expect(try store.readGeminiAPIKey() == nil)
    }

    @Test func `SecurityKeychainStore enforces AfterFirstUnlockThisDeviceOnly and omits shared access group`() throws {
        let liveStore = SecurityKeychainStore(service: "com.cubby.lessonvault.test")
        let addQuery = liveStore.makeAddQuery(
            account: SecurityKeychainStore.pairedMacCredentialsAccount,
            data: Data("secret".utf8)
        )

        #expect(addQuery[kSecClass as String] as? String == (kSecClassGenericPassword as String))
        #expect(addQuery[kSecAttrService as String] as? String == "com.cubby.lessonvault.test")
        #expect(
            addQuery[kSecAttrAccount as String] as? String
                == SecurityKeychainStore.pairedMacCredentialsAccount
        )
        #expect(
            addQuery[kSecAttrAccessible as String] as? String
                == (kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String)
        )
        // Must NEVER declare a shared Keychain access group with CubbyShareExtension.
        #expect(addQuery[kSecAttrAccessGroup as String] == nil)

        // Provisioned printer auth Keychain query must enforce the exact same security posture.
        let printAuthQuery = liveStore.makeAddQuery(
            account: SecurityKeychainStore.provisionedPrinterAuthAccount,
            data: Data("[]".utf8)
        )
        #expect(
            printAuthQuery[kSecAttrAccount as String] as? String
                == SecurityKeychainStore.provisionedPrinterAuthAccount
        )
        #expect(
            printAuthQuery[kSecAttrAccessible as String] as? String
                == (kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String)
        )
        #expect(printAuthQuery[kSecAttrAccessGroup as String] == nil)
    }

    @Test func `ProvisionedPrinterStore separates metadata from Keychain auth and replaces wholesale`() throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-print-store")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let keychain = InMemoryKeychainStore()
        let printerStore = ProvisionedPrinterStore(storage: storage, keychainStore: keychain)

        let payload1 = FfiPrintProvisioningPayload(
            schemaVersion: 1,
            provisionedAt: "2026-12-14T08:00:00Z",
            printers: [
                FfiProvisionedPrinter(
                    id: "school-c458",
                    name: "KONICA MINOLTA bizhub C458",
                    host: "192.168.48.255",
                    rawPort: 9100,
                    ippUri: "http://192.168.48.255:631/ipp",
                    driverDialect: .konicaMinoltaC458,
                    isDefault: true,
                    maxCopiesPerItem: 100,
                    maxTotalSheetsPerBatch: 500,
                    authStatus: .ready,
                    authSummary: "User Auth ready",
                    pjlAuthLines: [
                        "@PJL SET KMUSERNAME=\"teacher\"",
                        "@PJL SET KMUSERKEY2=\"SUPER_SECRET_CIPHERTEXT\"",
                    ]
                ),
            ]
        )

        try printerStore.replaceAll(from: payload1)

        // Metadata JSON on disk MUST NOT contain opaque PJL auth secrets.
        let metadataJSON = try String(contentsOf: storage.provisionedPrintersMetadataURL, encoding: .utf8)
        #expect(metadataJSON.contains("school-c458"))
        #expect(!metadataJSON.contains("SUPER_SECRET_CIPHERTEXT"))
        #expect(!metadataJSON.contains("KMUSERKEY2"))

        // Keychain holds the opaque auth lines and hydrates them only for Rust FFI.
        let uiPrinters = try printerStore.loadUIPrinters()
        #expect(uiPrinters.count == 1)
        #expect(uiPrinters[0].id == "school-c458")
        #expect(uiPrinters[0].authStatus == .ready)

        let ffiPrinters = try printerStore.loadFfiPrintersWithAuth()
        #expect(ffiPrinters.count == 1)
        #expect(ffiPrinters[0].pjlAuthLines.count == 2)
        #expect(ffiPrinters[0].pjlAuthLines[1].contains("SUPER_SECRET_CIPHERTEXT"))

        // Wholesale replacement removes deleted printers and revoked auth cleanly.
        let payload2 = FfiPrintProvisioningPayload(
            schemaVersion: 1,
            provisionedAt: "2026-12-15T08:00:00Z",
            printers: [
                FfiProvisionedPrinter(
                    id: "home-laser",
                    name: "Home Brother Laser",
                    host: "192.168.1.50",
                    rawPort: 9100,
                    ippUri: nil,
                    driverDialect: .genericCups,
                    isDefault: true,
                    maxCopiesPerItem: 50,
                    maxTotalSheetsPerBatch: 200,
                    authStatus: .notRequired,
                    authSummary: "No auth required",
                    pjlAuthLines: []
                ),
            ]
        )
        try printerStore.replaceAll(from: payload2)

        let replacedUI = try printerStore.loadUIPrinters()
        #expect(replacedUI.map(\.id) == ["home-laser"])
        #expect(try keychain.readProvisionedPrinterAuth().isEmpty)

        // clearAll removes metadata and Keychain auth completely.
        try printerStore.clearAll()
        #expect(try printerStore.loadUIPrinters().isEmpty)
        #expect(!FileManager.default.fileExists(atPath: storage.provisionedPrintersMetadataURL.path))
    }
}
