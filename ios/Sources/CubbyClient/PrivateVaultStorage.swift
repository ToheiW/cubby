import CubbyShareStaging
import Foundation
import os

public enum PrivateVaultStorageError: Error, Equatable, Sendable, LocalizedError {
    case applicationSupportUnavailable
    case appGroupPathRejected(String)
    case directoryPreparationFailed(String)

    public var errorDescription: String? {
        switch self {
        case .applicationSupportUnavailable:
            return "Private Application Support directory could not be resolved."
        case .appGroupPathRejected(let path):
            return "Vault storage must stay inside private Application Support, never an App Group container: \(path)"
        case .directoryPreparationFailed(let message):
            return "Failed to prepare private Vault storage: \(message)"
        }
    }
}

/// Manages the live iPhone Vault exclusively inside the main app's private `Application Support`
/// container (`NSFileProtectionCompleteUntilFirstUserAuthentication`) — never inside an App Group
/// container and never falling back to a purgeable `temporaryDirectory` — preventing `0xDEAD10CC`
/// RunningBoard kills and Quick Look App Group sandbox errors.
///
/// Also provides a sibling local directory (`CubbyLocal/`) for iPhone-only data such as Gemini
/// chat transcripts (`gemini-chat.sqlite`) strictly outside `vault.db`.
public struct PrivateVaultStorage: Equatable, Hashable, Sendable {
    public static let vaultFolderName = "CubbyVault"
    public static let localStateFolderName = "CubbyLocal"
    public static let faceCacheFolderName = "FaceCache"
    public static let faceCacheDatabaseFilename = "face-cache.sqlite"
    public static let geminiChatDatabaseFilename = "gemini-chat.sqlite"
    public static let provisionedPrintersFilename = "provisioned-printers.json"
    public static let officePrintPdfCacheFolderName = "PrintPdfCache"
    public static let vaultDatabaseFilename = "vault.db"

    /// Resolved private container base URL (`nil` only if the OS failed to resolve Application
    /// Support, in which case `prepareVaultDirectory()` / `resetVaultDirectory()` throw
    /// `PrivateVaultStorageError.applicationSupportUnavailable` instead of silently using `/tmp`).
    public let baseDirectoryURL: URL?

    public var vaultDirectoryURL: URL {
        resolvedFallbackBaseURL.appendingPathComponent(Self.vaultFolderName, isDirectory: true)
    }

    public var vaultDatabaseURL: URL {
        vaultDirectoryURL.appendingPathComponent(Self.vaultDatabaseFilename, isDirectory: false)
    }

    public var assetsDirectoryURL: URL {
        vaultDirectoryURL.appendingPathComponent("assets", isDirectory: true)
    }

    public var inboxDirectoryURL: URL {
        vaultDirectoryURL.appendingPathComponent("inbox", isDirectory: true)
    }

    /// Dedicated iPhone-local directory strictly outside `CubbyVault/` so raw Gemini chat
    /// transcripts never enter `vault.db` or sync to MacBook (`ADR-0016`).
    public var localStateDirectoryURL: URL {
        resolvedFallbackBaseURL.appendingPathComponent(Self.localStateFolderName, isDirectory: true)
    }

    public var geminiChatDatabaseURL: URL {
        localStateDirectoryURL.appendingPathComponent(
            Self.geminiChatDatabaseFilename,
            isDirectory: false
        )
    }

    /// Non-secret provisioned printer metadata file strictly outside `CubbyVault/` (`ADR-0011`, `ADR-0017`).
    /// Opaque `@PJL SET` auth lines are NEVER written here — they live exclusively in Keychain.
    public var provisionedPrintersMetadataURL: URL {
        localStateDirectoryURL.appendingPathComponent(
            Self.provisionedPrintersFilename,
            isDirectory: false
        )
    }

    /// Bounded out-of-Vault Office PDF cache synced from MacBook (`ADR-0017`).
    public var officePrintPdfCacheDirectoryURL: URL {
        localStateDirectoryURL.appendingPathComponent(
            Self.officePrintPdfCacheFolderName,
            isDirectory: true
        )
    }

    /// Dedicated device-local directory strictly outside `CubbyVault/` holding raw 128-d face
    /// embeddings (`ADR-0019`). Always marked `isExcludedFromBackup = true`.
    public var faceCacheDirectoryURL: URL {
        localStateDirectoryURL.appendingPathComponent(
            Self.faceCacheFolderName,
            isDirectory: true
        )
    }

    /// Device-local SQLite `FaceCache` database strictly outside `CubbyVault/` (`ADR-0019`).
    public var faceCacheDatabaseURL: URL {
        faceCacheDirectoryURL.appendingPathComponent(
            Self.faceCacheDatabaseFilename,
            isDirectory: false
        )
    }

    private var resolvedFallbackBaseURL: URL {
        baseDirectoryURL ?? URL(fileURLWithPath: "/nonexistent-application-support", isDirectory: true)
    }

    public init(baseDirectoryURL: URL) {
        self.baseDirectoryURL = baseDirectoryURL
    }

    /// Explicit optional initializer for testing unavailable Application Support handling without
    /// ever falling back to `temporaryDirectory`.
    public init(optionalBaseDirectoryURL: URL?) {
        self.baseDirectoryURL = optionalBaseDirectoryURL
    }

    /// Resolves the live app's private `Application Support` URL without performing synchronous
    /// disk creation on `MainActor` and without ever falling back to `temporaryDirectory`.
    public static func live(
        fileManager: FileManager = .default
    ) -> PrivateVaultStorage {
        let appSupportURL = fileManager.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        ).first
        return PrivateVaultStorage(optionalBaseDirectoryURL: appSupportURL)
    }

    /// Returns the validated private `Application Support` base directory URL, or throws
    /// `PrivateVaultStorageError.applicationSupportUnavailable` if unavailable.
    public func resolveBaseDirectoryURL() throws -> URL {
        guard let baseDirectoryURL else {
            throw PrivateVaultStorageError.applicationSupportUnavailable
        }
        try validatePrivateContainerPath(baseDirectoryURL)
        return baseDirectoryURL
    }

    /// Ensures the private `CubbyVault` (`assets/`, `inbox/`) and `CubbyLocal` directories exist
    /// with `NSFileProtectionCompleteUntilFirstUserAuthentication` on iOS, running off the
    /// cooperative thread pool.
    @discardableResult
    public func prepareVaultDirectory() async throws -> URL {
        try await CubbyBlockingExecutor.run {
            try self.prepareVaultDirectorySync()
        }
    }

    /// Synchronous implementation invoked via `CubbyBlockingExecutor`.
    @discardableResult
    public func prepareVaultDirectorySync() throws -> URL {
        let baseURL = try resolveBaseDirectoryURL()
        let vaultDir = baseURL.appendingPathComponent(Self.vaultFolderName, isDirectory: true)
        let assetsDir = vaultDir.appendingPathComponent("assets", isDirectory: true)
        let inboxDir = vaultDir.appendingPathComponent("inbox", isDirectory: true)
        let localDir = baseURL.appendingPathComponent(Self.localStateFolderName, isDirectory: true)
        let faceCacheDir = localDir.appendingPathComponent(Self.faceCacheFolderName, isDirectory: true)

        let fileManager = FileManager.default
        let directories = [vaultDir, assetsDir, inboxDir, localDir, faceCacheDir]

        for directory in directories {
            do {
                try fileManager.createDirectory(
                    at: directory,
                    withIntermediateDirectories: true,
                    attributes: Self.privateProtectionAttributes
                )
                try applyDataProtectionIfSupported(at: directory, fileManager: fileManager)
            } catch {
                CubbyLog.storage.error(
                    "Failed preparing private directory name=\(directory.lastPathComponent, privacy: .public): \(error.localizedDescription, privacy: .public)"
                )
                throw PrivateVaultStorageError.directoryPreparationFailed(
                    error.localizedDescription
                )
            }
        }

        // Exclude device-local biometric FaceCache from iCloud / iTunes backups (`ADR-0019`).
        try applyBackupExclusion(at: faceCacheDir)

        // Re-apply protection across existing SQLite primary, WAL, and SHM files for the synced
        // Vault DB, the iPhone-local Gemini chat DB, and the device-local FaceCache DB.
        let sqlitePaths = [
            vaultDir.appendingPathComponent(Self.vaultDatabaseFilename),
            vaultDir.appendingPathComponent("\(Self.vaultDatabaseFilename)-wal"),
            vaultDir.appendingPathComponent("\(Self.vaultDatabaseFilename)-shm"),
            localDir.appendingPathComponent(Self.geminiChatDatabaseFilename),
            localDir.appendingPathComponent("\(Self.geminiChatDatabaseFilename)-wal"),
            localDir.appendingPathComponent("\(Self.geminiChatDatabaseFilename)-shm"),
            faceCacheDir.appendingPathComponent(Self.faceCacheDatabaseFilename),
            faceCacheDir.appendingPathComponent("\(Self.faceCacheDatabaseFilename)-wal"),
            faceCacheDir.appendingPathComponent("\(Self.faceCacheDatabaseFilename)-shm"),
        ]
        for fileURL in sqlitePaths where fileManager.fileExists(atPath: fileURL.path) {
            do {
                try applyDataProtectionIfSupported(at: fileURL, fileManager: fileManager)
                if fileURL.deletingLastPathComponent().standardizedFileURL == faceCacheDir.standardizedFileURL {
                    try applyBackupExclusion(at: fileURL)
                }
            } catch {
                CubbyLog.storage.error(
                    "Failed applying file protection to \(fileURL.lastPathComponent, privacy: .public): \(error.localizedDescription, privacy: .public)"
                )
            }
        }

        CubbyLog.storage.info(
            "Prepared private Vault storage folder=\(Self.vaultFolderName, privacy: .public)"
        )
        return vaultDir
    }

    /// Deletes the existing private Vault directory and recreates a clean empty Vault directory
    /// with `NSFileProtectionCompleteUntilFirstUserAuthentication` (used by Ticket 08's
    /// *"Unpair & Switch Vault"* flow so switching to a new `vault_id` never contaminates data).
    @discardableResult
    public func resetVaultDirectory() async throws -> URL {
        try await CubbyBlockingExecutor.run {
            try self.resetVaultDirectorySync()
        }
    }

    @discardableResult
    public func resetVaultDirectorySync() throws -> URL {
        let baseURL = try resolveBaseDirectoryURL()
        let vaultDir = baseURL.appendingPathComponent(Self.vaultFolderName, isDirectory: true)
        let faceCacheDir = baseURL
            .appendingPathComponent(Self.localStateFolderName, isDirectory: true)
            .appendingPathComponent(Self.faceCacheFolderName, isDirectory: true)
        let fileManager = FileManager.default
        if fileManager.fileExists(atPath: vaultDir.path) {
            try fileManager.removeItem(at: vaultDir)
            CubbyLog.storage.notice("Cleared local private Vault directory for clean reset")
        }
        if fileManager.fileExists(atPath: faceCacheDir.path) {
            try fileManager.removeItem(at: faceCacheDir)
            CubbyLog.storage.notice("Cleared device-local FaceCache directory for clean Vault reset")
        }
        return try prepareVaultDirectorySync()
    }

    public func hasExistingVaultDatabase() -> Bool {
        guard let baseDirectoryURL else { return false }
        let dbURL = baseDirectoryURL
            .appendingPathComponent(Self.vaultFolderName, isDirectory: true)
            .appendingPathComponent(Self.vaultDatabaseFilename, isDirectory: false)
        return FileManager.default.fileExists(atPath: dbURL.path)
    }

    private func validatePrivateContainerPath(_ url: URL) throws {
        let normalized = url.standardizedFileURL.path
        if normalized.contains("/Shared/AppGroup/")
            || normalized.contains("/Group Containers/")
            || normalized.contains(ShareStagingConstants.stagingDirectoryName)
        {
            throw PrivateVaultStorageError.appGroupPathRejected(normalized)
        }
    }

    private static var privateProtectionAttributes: [FileAttributeKey: Any]? {
        #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        return [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        #else
        return nil
        #endif
    }

    /// Marks `url` as excluded from iCloud / iTunes backups (`ADR-0019`).
    public static func excludeFromBackup(at url: URL) throws {
        var mutableURL = url
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try mutableURL.setResourceValues(values)
    }

    private func applyBackupExclusion(at url: URL) throws {
        do {
            try Self.excludeFromBackup(at: url)
        } catch {
            CubbyLog.storage.error(
                "Failed setting isExcludedFromBackup on \(url.lastPathComponent, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            throw PrivateVaultStorageError.directoryPreparationFailed(
                error.localizedDescription
            )
        }
    }

    private func applyDataProtectionIfSupported(
        at url: URL,
        fileManager: FileManager
    ) throws {
        #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        try fileManager.setAttributes(
            [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
            ofItemAtPath: url.path
        )
        #else
        _ = (url, fileManager)
        #endif
    }
}
