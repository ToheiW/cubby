import Dispatch
import Foundation
import notify
import os

public enum ShareStagingConstants: Sendable {
    public static let defaultAppGroupIdentifier = "group.com.cubby.lessonvault"
    public static let stagingDirectoryName = "ShareStaging"
    public static let quarantineDirectoryName = "ShareStagingQuarantine"
    public static let manifestFilename = "manifest.json"
    public static let recentActivitiesFilename = "recent-activities.json"
    public static let darwinNotificationName = "com.cubby.lessonvault.shareStagingUpdated"
    public static let currentSchemaVersion = 2
    public static let minimumSupportedSchemaVersion = 1
    /// Age after which an unfinished `.tmp-*` staging directory is considered abandoned and safe
    /// to quarantine without racing an active Share Extension copy.
    public static let defaultStaleTemporaryAge: TimeInterval = 300
}

public enum ShareStagingError: Error, Equatable, Sendable, LocalizedError {
    case appGroupContainerUnavailable(String)
    case sourceNotRegularFile(String)
    case stagingFailed(String)
    case invalidManifest(String)

    public var errorDescription: String? {
        switch self {
        case .appGroupContainerUnavailable(let groupId):
            return "App Group container unavailable: \(groupId)"
        case .sourceNotRegularFile(let path):
            return "Share source is not a regular file: \(path)"
        case .stagingFailed(let message):
            return "Failed to stage shared file: \(message)"
        case .invalidManifest(let message):
            return "Invalid share staging manifest: \(message)"
        }
    }
}

/// Routing destination chosen in `CubbyShareExtension` (v2 manifests) or defaulted to
/// `.inbox` for backwards-compatible v1 manifests.
public enum ShareStagingDestination: Codable, Equatable, Hashable, Sendable {
    case inbox
    case classroomPhoto(activityId: String?)

    private enum CodingKeys: String, CodingKey {
        case kind
        case activityId
    }

    private enum Kind: String, Codable {
        case inbox
        case classroomPhoto
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try container.decode(Kind.self, forKey: .kind)
        switch kind {
        case .inbox:
            self = .inbox
        case .classroomPhoto:
            let activityId = try container.decodeIfPresent(String.self, forKey: .activityId)
            self = .classroomPhoto(activityId: activityId)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .inbox:
            try container.encode(Kind.inbox, forKey: .kind)
        case .classroomPhoto(let activityId):
            try container.encode(Kind.classroomPhoto, forKey: .kind)
            try container.encodeIfPresent(activityId, forKey: .activityId)
        }
    }
}

/// Lightweight **Photo Activity** summary cached inside the App Group container by `CubbyApp` so
/// pure-Swift `CubbyShareExtension` can offer destination chips without linking `CubbyCore`.
public struct ShareRecentActivity: Codable, Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let activityDate: String
    public let categoryLabel: String?

    public init(
        id: String,
        name: String,
        activityDate: String,
        categoryLabel: String? = nil
    ) {
        self.id = id
        self.name = name
        self.activityDate = activityDate
        self.categoryLabel = categoryLabel
    }
}

/// Snapshot of recent **Photo Activities** and today's sticky last-used Activity written into
/// `<AppGroup>/recent-activities.json` by `CubbyApp`.
public struct ShareRecentActivitiesSnapshot: Codable, Equatable, Sendable {
    public static let currentSchemaVersion = 1

    public let schemaVersion: Int
    public let updatedAt: Date
    public let lastUsedActivityId: String?
    public let lastUsedDate: String?
    public let activities: [ShareRecentActivity]

    public init(
        schemaVersion: Int = Self.currentSchemaVersion,
        updatedAt: Date = Date(),
        lastUsedActivityId: String? = nil,
        lastUsedDate: String? = nil,
        activities: [ShareRecentActivity]
    ) {
        self.schemaVersion = schemaVersion
        self.updatedAt = updatedAt
        self.lastUsedActivityId = lastUsedActivityId
        self.lastUsedDate = lastUsedDate
        self.activities = activities
    }

    /// Returns `lastUsedActivityId` when it matches `todayISO` and still exists in `activities`.
    public func stickyActivityId(forToday todayISO: String) -> String? {
        guard let lastUsedActivityId,
              lastUsedDate == todayISO,
              activities.contains(where: { $0.id == lastUsedActivityId })
        else {
            return nil
        }
        return lastUsedActivityId
    }
}

/// Minimal metadata written atomically beside a disk-copied payload inside
/// `<AppGroup>/ShareStaging/<uuid>/manifest.json`.
public struct ShareStagingManifest: Codable, Equatable, Hashable, Sendable {
    public let schemaVersion: Int
    public let id: UUID
    public let payloadFilename: String
    public let suggestedFilename: String
    public let utTypeIdentifier: String?
    public let byteSize: Int64
    public let createdAt: Date
    public let destination: ShareStagingDestination

    private enum CodingKeys: String, CodingKey {
        case schemaVersion
        case id
        case payloadFilename
        case suggestedFilename
        case utTypeIdentifier
        case byteSize
        case createdAt
        case destination
    }

    public init(
        schemaVersion: Int = ShareStagingConstants.currentSchemaVersion,
        id: UUID,
        payloadFilename: String,
        suggestedFilename: String,
        utTypeIdentifier: String?,
        byteSize: Int64,
        createdAt: Date,
        destination: ShareStagingDestination = .inbox
    ) {
        self.schemaVersion = schemaVersion
        self.id = id
        self.payloadFilename = payloadFilename
        self.suggestedFilename = suggestedFilename
        self.utTypeIdentifier = utTypeIdentifier
        self.byteSize = byteSize
        self.createdAt = createdAt
        self.destination = destination
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.schemaVersion = try container.decode(Int.self, forKey: .schemaVersion)
        self.id = try container.decode(UUID.self, forKey: .id)
        self.payloadFilename = try container.decode(String.self, forKey: .payloadFilename)
        self.suggestedFilename = try container.decode(String.self, forKey: .suggestedFilename)
        self.utTypeIdentifier = try container.decodeIfPresent(String.self, forKey: .utTypeIdentifier)
        self.byteSize = try container.decode(Int64.self, forKey: .byteSize)
        self.createdAt = try container.decode(Date.self, forKey: .createdAt)
        self.destination = try container.decodeIfPresent(
            ShareStagingDestination.self,
            forKey: .destination
        ) ?? .inbox
    }
}

public struct StagedShareItem: Equatable, Hashable, Sendable {
    public let manifest: ShareStagingManifest
    public let entryDirectoryURL: URL
    public let payloadFileURL: URL

    public init(manifest: ShareStagingManifest, entryDirectoryURL: URL, payloadFileURL: URL) {
        self.manifest = manifest
        self.entryDirectoryURL = entryDirectoryURL
        self.payloadFileURL = payloadFileURL
    }
}

public struct ShareStagingScanResult: Equatable, Sendable {
    public let validItems: [StagedShareItem]
    public let quarantinedEntryNames: [String]

    public init(validItems: [StagedShareItem], quarantinedEntryNames: [String]) {
        self.validItems = validItems
        self.quarantinedEntryNames = quarantinedEntryNames
    }
}

/// Lightweight Darwin notification bridge notifying `CubbyApp` when `CubbyShareExtension`
/// finishes staging a file into `<AppGroup>/ShareStaging/`.
public enum ShareStagingDarwinNotifier: Sendable {
    public static func postStagingUpdated(
        notificationName: String = ShareStagingConstants.darwinNotificationName
    ) {
        let status = notify_post(notificationName)
        if status == NOTIFY_STATUS_OK {
            CubbyLog.shareStaging.debug(
                "Posted Darwin share staging notification: \(notificationName, privacy: .public)"
            )
        } else {
            CubbyLog.shareStaging.warning(
                "notify_post returned status=\(status, privacy: .public) for \(notificationName, privacy: .public)"
            )
        }
    }
}

/// Observes a Darwin notification via `<notify.h>` (`notify_register_dispatch` / `notify_cancel`)
/// and forwards wakes to a `@Sendable` handler with zero raw pointer lifetimes and strict
/// compiler-checked `Sendable` conformance.
public final class DarwinNotificationObserver: Sendable {
    private let tokenLock = OSAllocatedUnfairLock<Int32?>(initialState: nil)
    private let queue: DispatchQueue

    public init(
        notificationName: String = ShareStagingConstants.darwinNotificationName,
        handler: @escaping @Sendable () -> Void
    ) {
        let observerQueue = DispatchQueue(
            label: "com.cubby.lessonvault.darwin-notify",
            qos: .utility
        )
        self.queue = observerQueue

        var token: Int32 = 0
        let status = notify_register_dispatch(notificationName, &token, observerQueue) { _ in
            handler()
        }
        if status == NOTIFY_STATUS_OK {
            let registeredToken = token
            tokenLock.withLock { $0 = registeredToken }
        } else {
            CubbyLog.shareStaging.error(
                "notify_register_dispatch failed status=\(status, privacy: .public) for \(notificationName, privacy: .public)"
            )
        }
    }

    deinit {
        invalidate()
    }

    public func invalidate() {
        let tokenToCancel = tokenLock.withLock { current -> Int32? in
            let existing = current
            current = nil
            return existing
        }
        if let tokenToCancel {
            notify_cancel(tokenToCancel)
        }
    }
}

/// Pure-Swift disk-to-disk staging store shared between `CubbyShareExtension` (writer) and
/// `CubbyApp` (ingestor).
///
/// Strictly copies payloads via `FileManager.copyItem` inside `autoreleasepool` and never loads
/// file payloads into `Data`, keeping Share Extension memory well under iOS's 120 MB Jetsam ceiling
/// and keeping SQLite completely out of the App Group container (`0xDEAD10CC` prevention).
public struct ShareStagingStore: Sendable {
    public let rootURL: URL
    public let darwinNotificationName: String

    public var stagingDirectoryURL: URL {
        rootURL.appendingPathComponent(ShareStagingConstants.stagingDirectoryName, isDirectory: true)
    }

    public var quarantineDirectoryURL: URL {
        rootURL.appendingPathComponent(
            ShareStagingConstants.quarantineDirectoryName,
            isDirectory: true
        )
    }

    public var recentActivitiesSnapshotURL: URL {
        rootURL.appendingPathComponent(
            ShareStagingConstants.recentActivitiesFilename,
            isDirectory: false
        )
    }

    public init(
        rootURL: URL,
        darwinNotificationName: String = ShareStagingConstants.darwinNotificationName
    ) {
        self.rootURL = rootURL
        self.darwinNotificationName = darwinNotificationName
    }

    public static func appGroup(
        identifier: String = ShareStagingConstants.defaultAppGroupIdentifier,
        darwinNotificationName: String = ShareStagingConstants.darwinNotificationName
    ) throws -> ShareStagingStore {
        guard let containerURL = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: identifier
        ) else {
            throw ShareStagingError.appGroupContainerUnavailable(identifier)
        }
        return ShareStagingStore(
            rootURL: containerURL,
            darwinNotificationName: darwinNotificationName
        )
    }

    /// Streams `sourceURL` into `<rootURL>/ShareStaging/<uuid>/` using `FileManager.copyItem`
    /// inside an `autoreleasepool`, writes `manifest.json` atomically, and atomically publishes
    /// the entry directory before posting a Darwin notification.
    @discardableResult
    public func stageFile(
        from sourceURL: URL,
        suggestedFilename: String? = nil,
        utTypeIdentifier: String? = nil,
        destination: ShareStagingDestination = .inbox,
        postNotification: Bool = true
    ) throws -> ShareStagingManifest {
        try autoreleasepool {
            let fileManager = FileManager.default
            let resolvedSourcePath = sourceURL.path

            guard let attributes = try? fileManager.attributesOfItem(atPath: resolvedSourcePath),
                  let fileType = attributes[.type] as? FileAttributeType,
                  fileType == .typeRegular
            else {
                throw ShareStagingError.sourceNotRegularFile(resolvedSourcePath)
            }

            let byteSize = (attributes[.size] as? NSNumber)?.int64Value ?? 0
            try fileManager.createDirectory(
                at: stagingDirectoryURL,
                withIntermediateDirectories: true
            )

            let entryId = UUID()
            let tempDirURL = stagingDirectoryURL.appendingPathComponent(
                ".tmp-\(entryId.uuidString)",
                isDirectory: true
            )
            let finalDirURL = stagingDirectoryURL.appendingPathComponent(
                entryId.uuidString,
                isDirectory: true
            )

            let cleanSuggestedName = Self.sanitizeFilename(
                suggestedFilename,
                fallbackURL: sourceURL
            )
            let payloadFilename = Self.makePayloadFilename(from: cleanSuggestedName)
            let payloadDestURL = tempDirURL.appendingPathComponent(payloadFilename, isDirectory: false)
            let manifestURL = tempDirURL.appendingPathComponent(
                ShareStagingConstants.manifestFilename,
                isDirectory: false
            )

            try fileManager.createDirectory(at: tempDirURL, withIntermediateDirectories: true)

            do {
                // Disk-to-disk copy without ever loading file contents into memory (`Data`).
                try fileManager.copyItem(at: sourceURL, to: payloadDestURL)

                let manifest = ShareStagingManifest(
                    id: entryId,
                    payloadFilename: payloadFilename,
                    suggestedFilename: cleanSuggestedName,
                    utTypeIdentifier: utTypeIdentifier,
                    byteSize: byteSize,
                    createdAt: Date(),
                    destination: destination
                )

                let encoder = JSONEncoder()
                encoder.dateEncodingStrategy = .iso8601
                encoder.outputFormatting = [.sortedKeys]
                let manifestData = try encoder.encode(manifest)
                try manifestData.write(to: manifestURL, options: [.atomic])

                try fileManager.moveItem(at: tempDirURL, to: finalDirURL)

                CubbyLog.shareStaging.info(
                    "Staged shared file id=\(entryId.uuidString, privacy: .public) bytes=\(byteSize, privacy: .public) name=\(cleanSuggestedName, privacy: .private)"
                )

                if postNotification {
                    ShareStagingDarwinNotifier.postStagingUpdated(
                        notificationName: darwinNotificationName
                    )
                }

                return manifest
            } catch {
                try? fileManager.removeItem(at: tempDirURL)
                CubbyLog.shareStaging.error(
                    "Failed to stage shared file: \(error.localizedDescription, privacy: .public)"
                )
                throw ShareStagingError.stagingFailed(error.localizedDescription)
            }
        }
    }

    /// Scans `<rootURL>/ShareStaging/` synchronously, returning all valid staged entries in FIFO
    /// creation order and quarantining corrupt, truncated, or stale partial entries so they never
    /// crash or block valid staged items. Fresh `.tmp-*` directories younger than
    /// `staleTemporaryAge` are skipped untouched to avoid racing live Share Extension copies.
    public func scanAndQuarantineCorruptEntries(
        staleTemporaryAge: TimeInterval = ShareStagingConstants.defaultStaleTemporaryAge,
        now: Date = Date()
    ) throws -> ShareStagingScanResult {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: stagingDirectoryURL.path) else {
            return ShareStagingScanResult(validItems: [], quarantinedEntryNames: [])
        }

        let entries = try fileManager.contentsOfDirectory(
            at: stagingDirectoryURL,
            includingPropertiesForKeys: [
                .isDirectoryKey,
                .isSymbolicLinkKey,
                .contentModificationDateKey,
            ],
            options: []
        )

        var validItems: [StagedShareItem] = []
        var quarantinedNames: [String] = []

        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601

        for entryURL in entries {
            let entryName = entryURL.lastPathComponent
            if entryName == ".DS_Store" {
                continue
            }

            // Active `.tmp-*` directories belong to an in-flight Share Extension write; only
            // quarantine them once they are older than `staleTemporaryAge`.
            if entryName.hasPrefix(".tmp-") {
                let modDate =
                    (try? entryURL.resourceValues(forKeys: [.contentModificationDateKey])
                        .contentModificationDate)
                    ?? (try? fileManager.attributesOfItem(atPath: entryURL.path)[.modificationDate]
                        as? Date)
                if let modDate, now.timeIntervalSince(modDate) < staleTemporaryAge {
                    CubbyLog.shareStaging.debug(
                        "Skipping active temporary staging directory \(entryName, privacy: .private)"
                    )
                    continue
                }
                quarantineEntry(at: entryURL, reason: "stale temporary staging directory")
                quarantinedNames.append(entryName)
                continue
            }

            guard let entryValues = try? entryURL.resourceValues(
                forKeys: [.isDirectoryKey, .isSymbolicLinkKey]
            ),
                entryValues.isDirectory == true,
                entryValues.isSymbolicLink != true
            else {
                quarantineEntry(at: entryURL, reason: "non-directory staging entry")
                quarantinedNames.append(entryName)
                continue
            }

            let manifestURL = entryURL.appendingPathComponent(
                ShareStagingConstants.manifestFilename,
                isDirectory: false
            )

            guard let manifestAttrs = try? fileManager.attributesOfItem(atPath: manifestURL.path),
                  (manifestAttrs[.type] as? FileAttributeType) == .typeRegular
            else {
                quarantineEntry(at: entryURL, reason: "missing manifest.json")
                quarantinedNames.append(entryName)
                continue
            }

            // Guard against corrupt oversized manifests (a valid manifest is < 4 KB).
            let manifestByteSize = (manifestAttrs[.size] as? NSNumber)?.int64Value ?? 0
            if manifestByteSize <= 0 || manifestByteSize > 65_536 {
                quarantineEntry(at: entryURL, reason: "invalid manifest size \(manifestByteSize)")
                quarantinedNames.append(entryName)
                continue
            }

            guard let manifestData = try? Data(contentsOf: manifestURL),
                  let manifest = try? decoder.decode(ShareStagingManifest.self, from: manifestData)
            else {
                quarantineEntry(at: entryURL, reason: "corrupt manifest JSON")
                quarantinedNames.append(entryName)
                continue
            }

            guard (ShareStagingConstants.minimumSupportedSchemaVersion ... ShareStagingConstants.currentSchemaVersion)
                .contains(manifest.schemaVersion)
            else {
                quarantineEntry(
                    at: entryURL,
                    reason: "unsupported manifest schema \(manifest.schemaVersion)"
                )
                quarantinedNames.append(entryName)
                continue
            }

            guard manifest.byteSize >= 0 else {
                quarantineEntry(
                    at: entryURL,
                    reason: "negative manifest byteSize \(manifest.byteSize)"
                )
                quarantinedNames.append(entryName)
                continue
            }

            guard Self.isSafeSinglePathComponent(manifest.payloadFilename) else {
                quarantineEntry(at: entryURL, reason: "unsafe payload filename")
                quarantinedNames.append(entryName)
                continue
            }

            let payloadURL = entryURL.appendingPathComponent(
                manifest.payloadFilename,
                isDirectory: false
            )
            guard let payloadAttrs = try? fileManager.attributesOfItem(atPath: payloadURL.path),
                  (payloadAttrs[.type] as? FileAttributeType) == .typeRegular
            else {
                quarantineEntry(at: entryURL, reason: "missing or non-regular payload file")
                quarantinedNames.append(entryName)
                continue
            }

            let actualByteSize = (payloadAttrs[.size] as? NSNumber)?.int64Value ?? -1
            guard actualByteSize == manifest.byteSize else {
                quarantineEntry(
                    at: entryURL,
                    reason: "payload size mismatch expected=\(manifest.byteSize) actual=\(actualByteSize)"
                )
                quarantinedNames.append(entryName)
                continue
            }

            validItems.append(
                StagedShareItem(
                    manifest: manifest,
                    entryDirectoryURL: entryURL,
                    payloadFileURL: payloadURL
                )
            )
        }

        validItems.sort { lhs, rhs in
            if lhs.manifest.createdAt != rhs.manifest.createdAt {
                return lhs.manifest.createdAt < rhs.manifest.createdAt
            }
            return lhs.manifest.id.uuidString < rhs.manifest.id.uuidString
        }

        return ShareStagingScanResult(
            validItems: validItems,
            quarantinedEntryNames: quarantinedNames.sorted()
        )
    }

    /// Async wrapper over `scanAndQuarantineCorruptEntries()` executing on a dedicated blocking
    /// GCD queue so Swift's cooperative thread pool is never blocked.
    public func scanAndQuarantineCorruptEntriesAsync(
        staleTemporaryAge: TimeInterval = ShareStagingConstants.defaultStaleTemporaryAge,
        now: Date = Date()
    ) async throws -> ShareStagingScanResult {
        try await CubbyBlockingExecutor.run {
            try self.scanAndQuarantineCorruptEntries(
                staleTemporaryAge: staleTemporaryAge,
                now: now
            )
        }
    }

    /// Moves a permanently un-ingestible staged entry out of `ShareStaging/` into
    /// `ShareStagingQuarantine/` so it does not loop forever on future foreground scans.
    public func quarantineEntry(at entryURL: URL, reason: String) {
        let fileManager = FileManager.default
        let entryName = entryURL.lastPathComponent
        CubbyLog.shareStaging.warning(
            "Quarantining corrupt/partial staged entry name=\(entryName, privacy: .private) reason=\(reason, privacy: .public)"
        )
        do {
            try fileManager.createDirectory(
                at: quarantineDirectoryURL,
                withIntermediateDirectories: true
            )
            let quarantineName = "\(entryName)-\(UUID().uuidString.prefix(8))"
            let destinationURL = quarantineDirectoryURL.appendingPathComponent(quarantineName)
            try fileManager.moveItem(at: entryURL, to: destinationURL)
        } catch {
            CubbyLog.shareStaging.error(
                "Quarantine move failed, removing broken entry: \(error.localizedDescription, privacy: .public)"
            )
            try? fileManager.removeItem(at: entryURL)
        }
    }

    public func quarantineEntryAsync(at entryURL: URL, reason: String) async {
        _ = try? await CubbyBlockingExecutor.run {
            self.quarantineEntry(at: entryURL, reason: reason)
        }
    }

    /// Removes a staged item directory idempotently (succeeds even if already removed).
    public func removeStagedItem(id: UUID) throws {
        let entryURL = stagingDirectoryURL.appendingPathComponent(
            id.uuidString,
            isDirectory: true
        )
        try removeStagedItem(at: entryURL)
    }

    /// Removes a staged item directory idempotently (succeeds even if already removed).
    public func removeStagedItem(at entryDirectoryURL: URL) throws {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: entryDirectoryURL.path) else {
            return
        }
        do {
            try fileManager.removeItem(at: entryDirectoryURL)
        } catch let error as NSError
            where error.domain == NSCocoaErrorDomain && error.code == NSFileNoSuchFileError
        {
            return
        }
    }

    public func removeStagedItemAsync(at entryDirectoryURL: URL) async throws {
        try await CubbyBlockingExecutor.run {
            try self.removeStagedItem(at: entryDirectoryURL)
        }
    }

    /// Writes the lightweight recent-Activities snapshot atomically to `<AppGroup>/recent-activities.json`
    /// outside `ShareStaging/` so `CubbyShareExtension` can render destination chips without linking `CubbyCore`.
    public func writeRecentActivitiesSnapshot(_ snapshot: ShareRecentActivitiesSnapshot) throws {
        try FileManager.default.createDirectory(at: rootURL, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys]
        let data = try encoder.encode(snapshot)
        try data.write(to: recentActivitiesSnapshotURL, options: [.atomic])
    }

    public func writeRecentActivitiesSnapshotAsync(_ snapshot: ShareRecentActivitiesSnapshot) async throws {
        try await CubbyBlockingExecutor.run {
            try self.writeRecentActivitiesSnapshot(snapshot)
        }
    }

    /// Reads `<AppGroup>/recent-activities.json`, returning `nil` cleanly when missing or unreadable.
    public func readRecentActivitiesSnapshot() -> ShareRecentActivitiesSnapshot? {
        guard let data = try? Data(contentsOf: recentActivitiesSnapshotURL) else {
            return nil
        }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let snapshot = try? decoder.decode(ShareRecentActivitiesSnapshot.self, from: data),
              snapshot.schemaVersion == ShareRecentActivitiesSnapshot.currentSchemaVersion
        else {
            return nil
        }
        return snapshot
    }

    public static func currentGregorianISODate(now: Date = Date(), timeZone: TimeZone = .current) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let components = calendar.dateComponents([.year, .month, .day], from: now)
        let year = components.year ?? 2026
        let month = components.month ?? 1
        let day = components.day ?? 1
        return String(format: "%04d-%02d-%02d", year, month, day)
    }

    public static func sanitizeFilename(_ suggested: String?, fallbackURL: URL) -> String {
        let raw = suggested?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .isEmpty == false
            ? suggested!.trimmingCharacters(in: .whitespacesAndNewlines)
            : fallbackURL.lastPathComponent

        let leaf = (raw as NSString).lastPathComponent
        let cleaned = leaf
            .replacingOccurrences(of: "/", with: "-")
            .replacingOccurrences(of: "\\", with: "-")
            .replacingOccurrences(of: "\0", with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)

        if cleaned.isEmpty || cleaned == "." || cleaned == ".." {
            let ext = fallbackURL.pathExtension
            return ext.isEmpty ? "Shared-File" : "Shared-File.\(ext)"
        }
        return cleaned
    }

    private static func makePayloadFilename(from suggestedFilename: String) -> String {
        let ext = (suggestedFilename as NSString).pathExtension
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let allowedExt = ext.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        if allowedExt.isEmpty {
            return "payload"
        }
        return "payload.\(allowedExt)"
    }

    private static func isSafeSinglePathComponent(_ value: String) -> Bool {
        guard !value.isEmpty,
              value != ".",
              value != "..",
              !value.contains("/"),
              !value.contains("\\"),
              !value.contains("\0")
        else {
            return false
        }
        return true
    }
}
