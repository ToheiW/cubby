import CubbyShareStaging
import Foundation
import os

public struct ShareStagingIngestionReport: Equatable, Sendable {
    public let ingestedItems: [MobileInboxItem]
    public let ingestedClassroomPhotos: [MobileClassroomPhoto]
    public let fallbackUnassignedPhotoIds: [String]
    public let quarantinedEntryNames: [String]
    public let failedItemIds: [UUID]

    public init(
        ingestedItems: [MobileInboxItem],
        ingestedClassroomPhotos: [MobileClassroomPhoto] = [],
        fallbackUnassignedPhotoIds: [String] = [],
        quarantinedEntryNames: [String],
        failedItemIds: [UUID]
    ) {
        self.ingestedItems = ingestedItems
        self.ingestedClassroomPhotos = ingestedClassroomPhotos
        self.fallbackUnassignedPhotoIds = fallbackUnassignedPhotoIds
        self.quarantinedEntryNames = quarantinedEntryNames
        self.failedItemIds = failedItemIds
    }
}

extension ShareStagingStore {
    /// Scans `<rootURL>/ShareStaging/` off the cooperative thread pool, quarantines any corrupt,
    /// truncated, or stale partial entries, routes each valid staged file according to its manifest
    /// `destination` (`.inbox` → `CubbyClient.ingestStagedInboxFile`, `.classroomPhoto` →
    /// `CubbyClient.importClassroomPhotos` with safe fallback to **Unassigned** if the target
    /// Activity was deleted before drain), removes each ingested staged directory idempotently, and
    /// quarantines permanently rejected (`CubbyFfiError.Validation`) entries while retaining transient
    /// I/O errors for retry.
    public func ingestPendingItems(
        into client: CubbyClient,
        staleTemporaryAge: TimeInterval = ShareStagingConstants.defaultStaleTemporaryAge,
        now: Date = Date()
    ) async -> ShareStagingIngestionReport {
        let scanResult: ShareStagingScanResult
        do {
            scanResult = try await scanAndQuarantineCorruptEntriesAsync(
                staleTemporaryAge: staleTemporaryAge,
                now: now
            )
        } catch {
            CubbyLog.shareStaging.error(
                "Failed scanning ShareStaging directory: \(error.localizedDescription, privacy: .public)"
            )
            return ShareStagingIngestionReport(
                ingestedItems: [],
                ingestedClassroomPhotos: [],
                fallbackUnassignedPhotoIds: [],
                quarantinedEntryNames: [],
                failedItemIds: []
            )
        }

        var ingested: [MobileInboxItem] = []
        var ingestedPhotos: [MobileClassroomPhoto] = []
        var fallbackUnassignedIds: [String] = []
        var quarantinedNames = scanResult.quarantinedEntryNames
        var failedIds: [UUID] = []

        for item in scanResult.validItems {
            do {
                switch item.manifest.destination {
                case .inbox:
                    let inboxItem = try await client.ingestStagedInboxFile(
                        stagedPath: item.payloadFileURL.path,
                        suggestedFilename: item.manifest.suggestedFilename
                    )
                    ingested.append(inboxItem)
                    try await removeStagedItemAsync(at: item.entryDirectoryURL)
                    CubbyLog.shareStaging.info(
                        "Ingested staged item id=\(item.manifest.id.uuidString, privacy: .public) into Inbox as \(inboxItem.relativePath, privacy: .private)"
                    )

                case .classroomPhoto(let requestedActivityId):
                    let (photos, didFallback) = try await importStagedClassroomPhoto(
                        item: item,
                        activityId: requestedActivityId,
                        into: client
                    )
                    ingestedPhotos.append(contentsOf: photos)
                    if didFallback {
                        fallbackUnassignedIds.append(contentsOf: photos.map(\.id))
                    }
                    try await removeStagedItemAsync(at: item.entryDirectoryURL)
                    CubbyLog.shareStaging.info(
                        "Ingested staged photo id=\(item.manifest.id.uuidString, privacy: .public) into Classroom Photos count=\(photos.count, privacy: .public) fallback=\(didFallback, privacy: .public)"
                    )
                }
            } catch let ffiError as CubbyFfiError {
                switch ffiError {
                case .Validation(let message):
                    // Permanently rejected by Vault validation (e.g. Office lock file / ignored name);
                    // quarantine so it does not fail repeatedly on every foreground return.
                    let entryName = item.entryDirectoryURL.lastPathComponent
                    await quarantineEntryAsync(
                        at: item.entryDirectoryURL,
                        reason: "permanent validation rejection: \(message)"
                    )
                    quarantinedNames.append(entryName)
                default:
                    // Transient I/O or DB error — leave staged for retry on next foreground return.
                    failedIds.append(item.manifest.id)
                    CubbyLog.shareStaging.error(
                        "Transient failure ingesting staged item id=\(item.manifest.id.uuidString, privacy: .public): \(ffiError.localizedDescription, privacy: .public)"
                    )
                }
            } catch {
                failedIds.append(item.manifest.id)
                CubbyLog.shareStaging.error(
                    "Failed ingesting staged item id=\(item.manifest.id.uuidString, privacy: .public): \(error.localizedDescription, privacy: .public)"
                )
            }
        }

        return ShareStagingIngestionReport(
            ingestedItems: ingested,
            ingestedClassroomPhotos: ingestedPhotos,
            fallbackUnassignedPhotoIds: fallbackUnassignedIds,
            quarantinedEntryNames: quarantinedNames.sorted(),
            failedItemIds: failedIds
        )
    }

    private func importStagedClassroomPhoto(
        item: StagedShareItem,
        activityId: String?,
        into client: CubbyClient
    ) async throws -> (photos: [MobileClassroomPhoto], didFallbackToUnassigned: Bool) {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-staged-photo-\(UUID().uuidString)", isDirectory: true)
        let namedSourceURL = try await CubbyBlockingExecutor.run {
            try autoreleasepool {
                let fm = FileManager.default
                try fm.createDirectory(at: tempDir, withIntermediateDirectories: true)
                let cleanName = ShareStagingStore.sanitizeFilename(
                    item.manifest.suggestedFilename,
                    fallbackURL: item.payloadFileURL
                )
                let destURL = tempDir.appendingPathComponent(cleanName, isDirectory: false)
                try fm.copyItem(at: item.payloadFileURL, to: destURL)
                return destURL
            }
        }
        defer {
            try? FileManager.default.removeItem(at: tempDir)
        }

        let inputs = [ImportMobileClassroomPhotoInput(sourcePath: namedSourceURL.path, capturedAt: nil)]
        do {
            let photos = try await client.importClassroomPhotos(activityId: activityId, files: inputs)
            return (photos, false)
        } catch let ffiError as CubbyFfiError {
            if case .NotFound = ffiError, activityId != nil {
                CubbyLog.shareStaging.warning(
                    "Target Activity missing during ShareStaging drain; falling back to Unassigned"
                )
                let photos = try await client.importClassroomPhotos(activityId: nil, files: inputs)
                return (photos, true)
            }
            throw ffiError
        }
    }
}
