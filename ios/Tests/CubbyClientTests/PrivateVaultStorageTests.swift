import CubbyClient
import Foundation
import Testing

@Suite("PrivateVaultStorage Layout & Reset")
struct PrivateVaultStorageTests {
    @Test func `prepares private vault and keeps Gemini chat DB outside CubbyVault`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-storage")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let vaultDir = try await storage.prepareVaultDirectory()

        #expect(vaultDir == storage.vaultDirectoryURL)
        #expect(FileManager.default.fileExists(atPath: storage.vaultDirectoryURL.path))
        #expect(FileManager.default.fileExists(atPath: storage.assetsDirectoryURL.path))
        #expect(FileManager.default.fileExists(atPath: storage.inboxDirectoryURL.path))
        #expect(FileManager.default.fileExists(atPath: storage.localStateDirectoryURL.path))

        // Gemini local chat DB must stay strictly outside CubbyVault (`vault.db` tree).
        #expect(!storage.geminiChatDatabaseURL.path.hasPrefix(storage.vaultDirectoryURL.path))
        #expect(storage.geminiChatDatabaseURL.lastPathComponent == "gemini-chat.sqlite")
    }

    @Test func `throws applicationSupportUnavailable instead of falling back to temporaryDirectory`() async {
        let storage = PrivateVaultStorage(optionalBaseDirectoryURL: nil)

        await #expect(throws: PrivateVaultStorageError.applicationSupportUnavailable) {
            _ = try await storage.prepareVaultDirectory()
        }
        await #expect(throws: PrivateVaultStorageError.applicationSupportUnavailable) {
            _ = try await storage.resetVaultDirectory()
        }
    }

    @Test func `rejects App Group container paths to prevent 0xDEAD10CC`() async throws {
        let appGroupURL = URL(
            fileURLWithPath: "/private/var/mobile/Containers/Shared/AppGroup/1234-5678",
            isDirectory: true
        )
        let storage = PrivateVaultStorage(baseDirectoryURL: appGroupURL)

        await #expect(throws: PrivateVaultStorageError.self) {
            _ = try await storage.prepareVaultDirectory()
        }
    }

    @Test func `resetVaultDirectory clears old vault cleanly for Vault switching`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-storage-reset")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let firstClient = try await CubbyClient.openPrivateVault(storage: storage)
        let firstVaultId = try await firstClient.syncStatus().vaultId
        #expect(storage.hasExistingVaultDatabase())

        // Write a local chat marker outside CubbyVault to verify reset preserves sibling local dir.
        let chatMarker = Data("local-chat".utf8)
        try chatMarker.write(to: storage.geminiChatDatabaseURL)

        _ = try await storage.resetVaultDirectory()
        #expect(!storage.hasExistingVaultDatabase())
        #expect(FileManager.default.fileExists(atPath: storage.geminiChatDatabaseURL.path))

        let secondClient = try await CubbyClient.openPrivateVault(storage: storage)
        let secondVaultId = try await secondClient.syncStatus().vaultId
        #expect(firstVaultId != secondVaultId)
    }
}
