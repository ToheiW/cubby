import CubbyShareStaging
import Foundation
import os

public struct ShareStagingIngestionReport: Equatable, Sendable {
    public let ingestedItems: [MobileInboxItem]
    public let quarantinedEntryNames: [String]
    public let failedItemIds: [UUID]

    public init(
        ingestedItems: [MobileInboxItem],
        quarantinedEntryNames: [String],
        failedItemIds: [UUID]
    ) {
        self.ingestedItems = ingestedItems
        self.quarantinedEntryNames = quarantinedEntryNames
        self.failedItemIds = failedItemIds
    }
}

extension ShareStagingStore {
    /// Scans `<rootURL>/ShareStaging/` off the cooperative thread pool, quarantines any corrupt,
    /// truncated, or stale partial entries, ingests every valid staged file into the local private
    /// Vault **Inbox** via `CubbyClient.ingestStagedInboxFile`, removes each ingested staged
    /// directory idempotently, and quarantines permanently rejected (`CubbyFfiError.Validation`)
    /// entries while retaining transient I/O errors for retry.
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
                quarantinedEntryNames: [],
                failedItemIds: []
            )
        }

        var ingested: [MobileInboxItem] = []
        var quarantinedNames = scanResult.quarantinedEntryNames
        var failedIds: [UUID] = []

        for item in scanResult.validItems {
            do {
                let inboxItem = try await client.ingestStagedInboxFile(
                    stagedPath: item.payloadFileURL.path,
                    suggestedFilename: item.manifest.suggestedFilename
                )
                ingested.append(inboxItem)
                try await removeStagedItemAsync(at: item.entryDirectoryURL)
                CubbyLog.shareStaging.info(
                    "Ingested staged item id=\(item.manifest.id.uuidString, privacy: .public) into Inbox as \(inboxItem.relativePath, privacy: .private)"
                )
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
            quarantinedEntryNames: quarantinedNames.sorted(),
            failedItemIds: failedIds
        )
    }
}
