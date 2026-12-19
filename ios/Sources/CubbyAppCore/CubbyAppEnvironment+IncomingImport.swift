import CubbyClient
import Foundation
import os

extension CubbyAppEnvironment {
    // MARK: - Free-Account Import (onOpenURL, AppIntents, Sticky Activity & App Group Snapshot)

    public var effectiveClassroomTodayISO: String {
        classPhotosStore?.effectiveTodayISO ?? todayOverride ?? CubbyISODate.todayISO()
    }

    public func stickyActivityIdForToday() -> String? {
        let validIds = Set((classPhotosStore?.activities ?? []).map(\.id))
        return stickyActivityStore.stickyActivityId(
            forToday: effectiveClassroomTodayISO,
            validActivityIds: validIds
        )
    }

    public func recordLastUsedPhotoActivity(activityId: String?) {
        guard let activityId, !activityId.isEmpty else { return }
        stickyActivityStore.record(activityId: activityId, dateISO: effectiveClassroomTodayISO)
        syncRecentActivitiesSnapshotIfProvisioned()
    }

    public func loadRecentPhotoActivitiesForImport(limit: Int = 12) async -> [MobilePhotoActivitySummary] {
        if let classPhotosStore {
            if classPhotosStore.photosView == nil {
                await classPhotosStore.load()
            }
            return Array(
                classPhotosStore.activities
                    .sorted { $0.activityDate > $1.activityDate }
                    .prefix(limit)
            )
        }
        guard let client else { return [] }
        guard let view = try? await client.classPhotos(todayOverride: todayOverride) else {
            return []
        }
        return Array(view.activities.sorted { $0.activityDate > $1.activityDate }.prefix(limit))
    }

    /// Writes a lightweight recent-Activities JSON snapshot into the App Group container when
    /// provisioned; silently skipped with zero errors when App Groups are absent.
    public func syncRecentActivitiesSnapshotIfProvisioned() {
        _ = ensureSnapshotSyncTaskStarted()
    }

    public func syncRecentActivitiesSnapshotIfProvisionedAsync() async {
        guard let task = ensureSnapshotSyncTaskStarted() else { return }
        await task.value
    }

    private func ensureSnapshotSyncTaskStarted() -> Task<Void, Never>? {
        guard !isResettingVault, shareStagingStore != nil else { return nil }
        if let active = snapshotSyncTask {
            needsAnotherSnapshotSync = true
            return active
        }

        let task = Task { [weak self] in
            guard let self else { return }
            defer { self.snapshotSyncTask = nil }

            repeat {
                self.needsAnotherSnapshotSync = false
                guard !self.isResettingVault,
                      let shareStagingStore = self.shareStagingStore,
                      !Task.isCancelled
                else {
                    break
                }
                let activities = Array(
                    (self.classPhotosStore?.activities ?? [])
                        .sorted { $0.activityDate > $1.activityDate }
                        .prefix(12)
                )
                let mapped = activities.map { activity in
                    ShareRecentActivity(
                        id: activity.id,
                        name: activity.name,
                        activityDate: activity.activityDate,
                        categoryLabel: activity.category?.label
                    )
                }
                let sticky = self.stickyActivityStore.rawStickySelection()
                let snapshot = ShareRecentActivitiesSnapshot(
                    updatedAt: Date(),
                    lastUsedActivityId: sticky.activityId,
                    lastUsedDate: sticky.dateISO,
                    activities: mapped
                )
                try? await shareStagingStore.writeRecentActivitiesSnapshotAsync(snapshot)
            } while self.needsAnotherSnapshotSync && !self.isResettingVault && !Task.isCancelled
        }

        snapshotSyncTask = task
        return task
    }

    /// Switches to the **Library** tab and opens the **Inbox** triage/print sheet directly.
    public func openInbox() {
        selectedTab = .library
        isInboxSheetPresented = true
    }

    /// Renders HTML (or a Gemini Markdown-fenced HTML response) to an A4 PDF via `pdfRenderer`
    /// and ingests it directly into the local **Cubby Inbox** for triage and printing.
    public func renderHTMLToInboxPDF(
        html: String,
        suggestedFilename: String? = nil,
        fallbackFilename: String? = nil,
        baseURL: URL? = nil
    ) async throws -> MobileInboxItem {
        await bootstrapIfNeeded()
        guard !isResettingVault, let activeClient = client else {
            throw PdfRendererError.webViewLoadFailed("Cubby Vault is not ready.")
        }

        let printableHTML = HTMLInboxPayloadExtractor.preparePrintableHTML(
            from: html,
            title: suggestedFilename
        )
        let pdfFilename = HTMLInboxPayloadExtractor.suggestedPDFFilename(
            preferredName: suggestedFilename,
            html: printableHTML,
            fallbackFilename: fallbackFilename
        )

        let pdfData = try await pdfRenderer.renderHTMLToA4PDF(
            html: printableHTML,
            baseURL: baseURL
        )
        guard !pdfData.isEmpty else {
            throw PdfRendererError.emptyPDF
        }

        let (tempDir, tempPDFURL) = try await CubbyBlockingExecutor.run {
            let dir = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-html-pdf-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let pdfURL = dir.appendingPathComponent(pdfFilename, isDirectory: false)
            do {
                try pdfData.write(to: pdfURL, options: .atomic)
                return (dir, pdfURL)
            } catch {
                try? FileManager.default.removeItem(at: dir)
                throw error
            }
        }

        let inboxItem: MobileInboxItem
        do {
            inboxItem = try await activeClient.ingestStagedInboxFile(
                stagedPath: tempPDFURL.path,
                suggestedFilename: pdfFilename
            )
        } catch {
            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: tempDir)
            }
            throw error
        }

        try? await CubbyBlockingExecutor.run {
            try? FileManager.default.removeItem(at: tempDir)
        }

        lastInboxIngestionDate = Date()
        await refreshAllOpenStores()
        return inboxItem
    }

    /// Handles incoming files delivered via `CFBundleDocumentTypes` + `.onOpenURL` (`LSSupportsOpeningDocumentsInPlace = NO`).
    /// - HTML files (`.html`, `.htm`, `.xhtml`) are automatically rendered to A4 PDFs via
    ///   `pdfRenderer` and saved into **Cubby Inbox** (falling back to raw Inbox ingest on render error).
    /// - Other non-image files route directly into **Cubby Inbox** and clean up temporary `Documents/Inbox` copies.
    /// - Image files stage into a temporary intake copy (cleaning `Documents/Inbox`) and open the
    ///   compact in-app routing sheet defaulting to **Classroom Photos** (with sticky today Activity
    ///   and recent Activity chips) alongside a 1-tap switch to **Cubby Inbox**.
    public func handleIncomingOpenURL(_ url: URL) async {
        guard url.isFileURL else { return }
        await bootstrapIfNeeded()
        guard !isResettingVault, let activeClient = client else { return }

        let didAccessScope = url.startAccessingSecurityScopedResource()
        defer {
            if didAccessScope {
                url.stopAccessingSecurityScopedResource()
            }
        }

        let isSystemInboxCopy = IncomingFileClassifier.isSystemDocumentsInboxURL(url)
        let isImage = IncomingFileClassifier.isImageFileURL(url)

        if !isImage {
            if IncomingFileClassifier.isHTMLFileURL(url) {
                do {
                    let rawHTML = try await CubbyBlockingExecutor.run {
                        let data = try Data(contentsOf: url)
                        if let utf8 = String(data: data, encoding: .utf8) {
                            return utf8
                        }
                        if let latin1 = String(data: data, encoding: .isoLatin1) {
                            return latin1
                        }
                        throw PdfRendererError.webViewLoadFailed("Unable to decode HTML file text.")
                    }
                    let trimmed = rawHTML.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else {
                        throw PdfRendererError.emptyPDF
                    }
                    let inboxItem = try await renderHTMLToInboxPDF(
                        html: trimmed,
                        fallbackFilename: url.lastPathComponent,
                        baseURL: url.deletingLastPathComponent()
                    )
                    if isSystemInboxCopy {
                        try? FileManager.default.removeItem(at: url)
                    }
                    lastOpenURLRoutingOutcome = .routedToInbox(
                        filename: inboxItem.filename,
                        relativePath: inboxItem.relativePath
                    )
                    openInbox()
                    CubbyLog.ui.info(
                        "Converted incoming HTML URL to A4 PDF in Cubby Inbox path=\(inboxItem.relativePath, privacy: .private)"
                    )
                    return
                } catch {
                    CubbyLog.ui.error(
                        "Failed converting incoming HTML URL to PDF; falling back to raw Inbox import: \(error.localizedDescription, privacy: .public)"
                    )
                }
            }

            do {
                let inboxItem = try await activeClient.ingestStagedInboxFile(
                    stagedPath: url.path,
                    suggestedFilename: url.lastPathComponent
                )
                if isSystemInboxCopy {
                    try? FileManager.default.removeItem(at: url)
                }
                lastInboxIngestionDate = Date()
                lastOpenURLRoutingOutcome = .routedToInbox(
                    filename: inboxItem.filename,
                    relativePath: inboxItem.relativePath
                )
                openInbox()
                CubbyLog.ui.info(
                    "Routed incoming non-image URL directly to Cubby Inbox path=\(inboxItem.relativePath, privacy: .private)"
                )
                await refreshAllOpenStores()
            } catch {
                CubbyLog.ui.error(
                    "Failed routing incoming non-image URL to Inbox: \(error.localizedDescription, privacy: .public)"
                )
            }
            return
        }

        do {
            let stagedFile = try await CubbyBlockingExecutor.run {
                try IncomingFileClassifier.stageIncomingFileCopy(from: url)
            }
            if isSystemInboxCopy {
                try? FileManager.default.removeItem(at: url)
            }

            let recent = await loadRecentPhotoActivitiesForImport()
            let stickyId = stickyActivityIdForToday()

            if var existing = pendingIncomingPhotoBatch {
                existing.files.append(stagedFile)
                pendingIncomingPhotoBatch = existing
            } else {
                pendingIncomingPhotoBatch = IncomingPhotoRoutingBatch(
                    files: [stagedFile],
                    destination: .classroomPhotos(activityId: stickyId),
                    recentActivities: recent,
                    stickyTodayActivityId: stickyId
                )
            }
            activeIncomingPhotoStagedFiles.append(stagedFile)
        } catch {
            CubbyLog.ui.error(
                "Failed staging incoming image URL: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    public func selectIncomingPhotoDestination(_ destination: IncomingPhotoDestination) {
        guard var batch = pendingIncomingPhotoBatch else { return }
        batch.destination = destination
        pendingIncomingPhotoBatch = batch
    }

    public func confirmIncomingPhotoRouting() async throws {
        guard let batch = pendingIncomingPhotoBatch, let activeClient = client else { return }

        switch batch.destination {
        case .classroomPhotos(let requestedActivityId):
            let result = try await importClassroomPhotosFilesWithFallback(
                fileURLs: batch.files.map(\.stagedURL),
                requestedActivityId: requestedActivityId
            )
            lastOpenURLRoutingOutcome = .routedToClassroomPhotos(
                activityId: result.resolvedActivityId,
                photoIds: result.photos.map(\.id),
                didFallbackToUnassigned: result.didFallbackToUnassigned
            )
            await refreshAllOpenStores()

        case .inbox:
            var lastIngested: MobileInboxItem?
            for file in batch.files {
                let item = try await activeClient.ingestStagedInboxFile(
                    stagedPath: file.stagedURL.path,
                    suggestedFilename: file.originalFilename
                )
                lastIngested = item
            }
            lastInboxIngestionDate = Date()
            if let lastIngested {
                lastOpenURLRoutingOutcome = .routedToInbox(
                    filename: lastIngested.filename,
                    relativePath: lastIngested.relativePath
                )
            }
            await refreshAllOpenStores()
        }

        let filesToClean = batch.files
        let cleanedURLs = Set(filesToClean.map(\.stagedURL))
        activeIncomingPhotoStagedFiles.removeAll { cleanedURLs.contains($0.stagedURL) }
        pendingIncomingPhotoBatch = nil
        try? await CubbyBlockingExecutor.run {
            IncomingFileClassifier.cleanupStagedFiles(filesToClean)
        }
    }

    public func cancelIncomingPhotoRouting() {
        let filesToClean = pendingIncomingPhotoBatch?.files ?? activeIncomingPhotoStagedFiles
        pendingIncomingPhotoBatch = nil
        activeIncomingPhotoStagedFiles.removeAll()
        if !filesToClean.isEmpty {
            IncomingFileClassifier.cleanupStagedFiles(filesToClean)
        }
    }

    /// Cleans up any staged temporary intake copies left behind if the user swiped down to
    /// dismiss `IncomingPhotoRoutingSheet` (when SwiftUI sets `pendingIncomingPhotoBatch = nil`
    /// without invoking `cancelIncomingPhotoRouting()`).
    public func cleanupOrphanedIncomingPhotoBatchIfNeeded() {
        guard pendingIncomingPhotoBatch == nil, !activeIncomingPhotoStagedFiles.isEmpty else {
            return
        }
        let orphaned = activeIncomingPhotoStagedFiles
        activeIncomingPhotoStagedFiles.removeAll()
        IncomingFileClassifier.cleanupStagedFiles(orphaned)
    }

    func triggerLocalCoreMLAnalysisAfterImport(
        activityId: String?,
        photoIds: [String]
    ) {
        onQueueLocalCoreMLAnalysis?(activityId, photoIds)
        guard let activityId, !activityId.isEmpty, let faceAnalysisStore else { return }
        Task {
            await faceAnalysisStore.onPhotosImported(activityId: activityId)
        }
    }

    func importClassroomPhotosFilesWithFallback(
        fileURLs: [URL],
        requestedActivityId: String?
    ) async throws -> (photos: [MobileClassroomPhoto], resolvedActivityId: String?, didFallbackToUnassigned: Bool) {
        guard !fileURLs.isEmpty else {
            return ([], requestedActivityId, false)
        }

        do {
            let photos: [MobileClassroomPhoto]
            if let classPhotosStore {
                photos = try await classPhotosStore.importStagedPhotoFiles(
                    activityId: requestedActivityId,
                    fileURLs: fileURLs
                )
            } else if let client {
                let inputs = fileURLs.map { ImportMobileClassroomPhotoInput(sourcePath: $0.path, capturedAt: nil) }
                photos = try await client.importClassroomPhotos(activityId: requestedActivityId, files: inputs)
                recordLastUsedPhotoActivity(activityId: requestedActivityId)
                triggerLocalCoreMLAnalysisAfterImport(
                    activityId: requestedActivityId,
                    photoIds: photos.map(\.id)
                )
            } else {
                photos = []
            }
            return (photos, requestedActivityId, false)
        } catch let ffiError as CubbyFfiError {
            if case .NotFound = ffiError, requestedActivityId != nil {
                CubbyLog.ui.warning("Requested Activity not found during photo import; falling back to Unassigned")
                let photos: [MobileClassroomPhoto]
                if let classPhotosStore {
                    photos = try await classPhotosStore.importStagedPhotoFiles(
                        activityId: nil,
                        fileURLs: fileURLs
                    )
                } else if let client {
                    let inputs = fileURLs.map { ImportMobileClassroomPhotoInput(sourcePath: $0.path, capturedAt: nil) }
                    photos = try await client.importClassroomPhotos(activityId: nil, files: inputs)
                    triggerLocalCoreMLAnalysisAfterImport(
                        activityId: nil,
                        photoIds: photos.map(\.id)
                    )
                } else {
                    photos = []
                }
                return (photos, nil, true)
            }
            throw ffiError
        }
    }
}
