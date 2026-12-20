import CubbyClient
import Dispatch
import Foundation
import Observation
import os

/// Describes an **Asset** that could not be included in a share batch.
public nonisolated struct SkippedShareAsset: Equatable, Sendable {
    public let id: String
    public let title: String
    public let reason: String

    public init(id: String, title: String, reason: String) {
        self.id = id
        self.title = title
        self.reason = reason
    }
}

/// Prepared result of staging one or more **Assets** for the native iOS share sheet.
public nonisolated struct AssetShareBatchResult: Equatable, Sendable {
    public let fileURLs: [URL]
    public let textItems: [String]
    public let stagingDirectoryURL: URL?
    public let skippedAssets: [SkippedShareAsset]

    public init(
        fileURLs: [URL],
        textItems: [String],
        stagingDirectoryURL: URL?,
        skippedAssets: [SkippedShareAsset]
    ) {
        self.fileURLs = fileURLs
        self.textItems = textItems
        self.stagingDirectoryURL = stagingDirectoryURL
        self.skippedAssets = skippedAssets
    }

    public var hasShareableItems: Bool {
        !fileURLs.isEmpty || !textItems.isEmpty
    }

    /// Items handed directly to `UIActivityViewController`.
    public var activityItems: [Any] {
        var items: [Any] = []
        items.append(contentsOf: fileURLs)
        items.append(contentsOf: textItems)
        return items
    }

    /// Human-readable summary when some Assets were skipped.
    public var skippedNotice: String? {
        guard !skippedAssets.isEmpty else { return nil }
        if skippedAssets.count == 1, let first = skippedAssets.first {
            return "Skipped \"\(first.title)\" — \(first.reason)"
        }
        return "Skipped \(skippedAssets.count) unavailable files."
    }
}

/// Pure, testable helpers for preparing friendly-filename share URLs and cleaning up temp staging.
public nonisolated enum AssetSharePreparation: Sendable {
    private static let stagingQueue = DispatchQueue(
        label: "com.cubby.lessonvault.asset-share-staging",
        qos: .userInitiated
    )

    public static func isShareable(_ asset: MobileAssetSummary) -> Bool {
        if asset.kind == .text, asset.localFilePath?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty != false {
            return !formattedTextContent(for: asset).isEmpty
        }
        if asset.isMissing {
            return false
        }
        guard let path = asset.localFilePath?.trimmingCharacters(in: .whitespacesAndNewlines),
              !path.isEmpty
        else {
            return false
        }
        return true
    }

    public static func formattedTextContent(for asset: MobileAssetSummary) -> String {
        let title = asset.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let body = asset.notesMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
        if !title.isEmpty && !body.isEmpty {
            return "\(title)\n\n\(body)"
        }
        return title.isEmpty ? body : title
    }

    /// Produces a clean, filesystem-safe filename preserving the original extension so apps like
    /// WeChat display the teacher's filename instead of a Vault UUID path.
    public static func sanitizedFilename(for asset: MobileAssetSummary) -> String {
        let rawFilename = asset.filename?.trimmingCharacters(in: .whitespacesAndNewlines)
        let fallbackExt = asset.localFilePath.map { URL(fileURLWithPath: $0).pathExtension } ?? ""

        let baseCandidate: String
        if let rawFilename, !rawFilename.isEmpty {
            baseCandidate = rawFilename
        } else {
            let cleanTitle = asset.title.trimmingCharacters(in: .whitespacesAndNewlines)
            if !cleanTitle.isEmpty {
                baseCandidate = cleanTitle
            } else {
                baseCandidate = fallbackExt.isEmpty ? "Asset" : "Asset.\(fallbackExt)"
            }
        }

        var sanitized = baseCandidate
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "\\", with: "_")
            .replacingOccurrences(of: ":", with: "_")
            .replacingOccurrences(of: "\0", with: "")
        sanitized = String(sanitized.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) })
            .trimmingCharacters(in: .whitespacesAndNewlines)

        // Ensure hidden dotfiles aren't produced accidentally.
        while sanitized.hasPrefix(".") {
            sanitized.removeFirst()
        }
        if sanitized.isEmpty {
            return fallbackExt.isEmpty ? "Asset" : "Asset.\(fallbackExt)"
        }

        // Preserve source extension unless the sanitized name already ends with the same extension
        // (so dotted titles like "Ch. 2 Notes" or "Unit 3.4" keep ".pdf").
        let sanitizedURL = URL(fileURLWithPath: sanitized)
        if !fallbackExt.isEmpty && sanitizedURL.pathExtension.lowercased() != fallbackExt.lowercased() {
            return "\(sanitized).\(fallbackExt)"
        }
        return sanitized
    }

    /// Ensures filenames within a single multi-file share batch do not collide.
    public static func uniqueFilename(_ candidate: String, usedNames: inout Set<String>) -> String {
        let lowerCandidate = candidate.lowercased()
        if usedNames.insert(lowerCandidate).inserted {
            return candidate
        }

        let url = URL(fileURLWithPath: candidate)
        let ext = url.pathExtension
        let stem = url.deletingPathExtension().lastPathComponent
        var counter = 2
        while true {
            let nextName = ext.isEmpty ? "\(stem) (\(counter))" : "\(stem) (\(counter)).\(ext)"
            if usedNames.insert(nextName.lowercased()).inserted {
                return nextName
            }
            counter += 1
        }
    }

    /// Prepares isolated staged file copies (CoW clone on APFS — never hardlinking live Vault
    /// blobs) and text items for sharing off `MainActor`.
    /// Rejects paths escaping `vaultURL` via `QuickLookPreviewService`.
    public static func prepareItemsAsync(
        for assets: [MobileAssetSummary],
        vaultURL: URL,
        stagingRootURL: URL
    ) async -> AssetShareBatchResult {
        await withCheckedContinuation { continuation in
            stagingQueue.async {
                let result = prepareItems(
                    for: assets,
                    vaultURL: vaultURL,
                    stagingRootURL: stagingRootURL
                )
                continuation.resume(returning: result)
            }
        }
    }

    /// Prepares isolated staged file copies (`FileManager.copyItem`, CoW clone on APFS — never
    /// hardlinking live Vault files) and text items for sharing.
    /// Rejects paths escaping `vaultURL` via `QuickLookPreviewService`.
    public static func prepareItems(
        for assets: [MobileAssetSummary],
        vaultURL: URL,
        stagingRootURL: URL
    ) -> AssetShareBatchResult {
        var seenAssetIds = Set<String>()
        let uniqueAssets = assets.filter { seenAssetIds.insert($0.id).inserted }

        var fileURLs: [URL] = []
        var textItems: [String] = []
        var skipped: [SkippedShareAsset] = []
        var usedNames = Set<String>()

        let fileManager = FileManager.default
        let batchDirectory = stagingRootURL.appendingPathComponent(UUID().uuidString, isDirectory: true)
        var createdBatchDirectory = false

        for asset in uniqueAssets {
            let trimmedPath = asset.localFilePath?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""

            if asset.kind == .text && trimmedPath.isEmpty {
                let text = formattedTextContent(for: asset)
                if text.isEmpty {
                    skipped.append(
                        SkippedShareAsset(
                            id: asset.id,
                            title: asset.title,
                            reason: "No text content to share."
                        )
                    )
                } else {
                    textItems.append(text)
                }
                continue
            }

            if asset.isMissing {
                skipped.append(
                    SkippedShareAsset(
                        id: asset.id,
                        title: asset.title,
                        reason: "File is not available on this iPhone."
                    )
                )
                continue
            }

            guard !trimmedPath.isEmpty else {
                skipped.append(
                    SkippedShareAsset(
                        id: asset.id,
                        title: asset.title,
                        reason: "No local file is attached."
                    )
                )
                continue
            }

            let sourceURL: URL
            do {
                sourceURL = try QuickLookPreviewService.validateAndResolveFileURL(
                    localFilePath: trimmedPath,
                    vaultURL: vaultURL,
                    expectedFilename: asset.filename
                )
            } catch {
                skipped.append(
                    SkippedShareAsset(
                        id: asset.id,
                        title: asset.title,
                        reason: error.localizedDescription
                    )
                )
                continue
            }

            if !createdBatchDirectory {
                do {
                    try fileManager.createDirectory(at: batchDirectory, withIntermediateDirectories: true)
                    createdBatchDirectory = true
                } catch {
                    CubbyLog.storage.error(
                        "Failed creating share staging directory: \(error.localizedDescription, privacy: .public)"
                    )
                    skipped.append(
                        SkippedShareAsset(
                            id: asset.id,
                            title: asset.title,
                            reason: "Could not prepare file for sharing."
                        )
                    )
                    continue
                }
            }

            let cleanName = uniqueFilename(sanitizedFilename(for: asset), usedNames: &usedNames)
            let destURL = batchDirectory.appendingPathComponent(cleanName, isDirectory: false)

            do {
                try fileManager.copyItem(at: sourceURL, to: destURL)
                fileURLs.append(destURL)
            } catch {
                CubbyLog.storage.error(
                    "Failed staging shared asset copy: \(error.localizedDescription, privacy: .public)"
                )
                skipped.append(
                    SkippedShareAsset(
                        id: asset.id,
                        title: asset.title,
                        reason: "Could not copy file for sharing."
                    )
                )
            }
        }

        let stagingDirectoryURL: URL?
        if createdBatchDirectory && !fileURLs.isEmpty {
            stagingDirectoryURL = batchDirectory
        } else {
            if createdBatchDirectory {
                cleanupStagingDirectory(batchDirectory)
            }
            stagingDirectoryURL = nil
        }

        return AssetShareBatchResult(
            fileURLs: fileURLs,
            textItems: textItems,
            stagingDirectoryURL: stagingDirectoryURL,
            skippedAssets: skipped
        )
    }

    public static func cleanupStagingDirectory(_ url: URL?) {
        guard let url else { return }
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: url.path) else { return }
        do {
            try fileManager.removeItem(at: url)
        } catch {
            CubbyLog.storage.warning(
                "Failed removing temp share staging directory: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    /// Removes stale temporary share subdirectories left behind by a prior terminated session.
    public static func pruneStaleStagingDirectories(in stagingRootURL: URL) {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: stagingRootURL.path) else { return }
        do {
            let entries = try fileManager.contentsOfDirectory(
                at: stagingRootURL,
                includingPropertiesForKeys: nil,
                options: []
            )
            for entry in entries {
                try? fileManager.removeItem(at: entry)
            }
        } catch {
            CubbyLog.storage.warning(
                "Failed enumerating stale share staging directories: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    /// Runs stale staging cleanup on the dedicated serial staging queue so it never blocks
    /// `MainActor` and always completes before any subsequent `prepareItemsAsync` call.
    public static func scheduleStaleStagingCleanup(in stagingRootURL: URL) {
        stagingQueue.async {
            pruneStaleStagingDirectories(in: stagingRootURL)
        }
    }
}

/// Value-type multi-select state for picking a subset of **Assets** to share together.
public nonisolated struct AssetShareSelection: Equatable, Sendable {
    public private(set) var selectedIds: Set<String>

    public init(selectedIds: Set<String> = []) {
        self.selectedIds = selectedIds
    }

    public var count: Int {
        selectedIds.count
    }

    public var isEmpty: Bool {
        selectedIds.isEmpty
    }

    public func isSelected(_ id: String) -> Bool {
        selectedIds.contains(id)
    }

    public mutating func toggle(_ id: String) {
        if selectedIds.contains(id) {
            selectedIds.remove(id)
        } else {
            selectedIds.insert(id)
        }
    }

    public mutating func selectAll(from assets: [MobileAssetSummary]) {
        selectedIds = Set(assets.filter(AssetSharePreparation.isShareable).map(\.id))
    }

    public mutating func clear() {
        selectedIds.removeAll()
    }

    public func selectedAssets(from assets: [MobileAssetSummary]) -> [MobileAssetSummary] {
        assets.filter { selectedIds.contains($0.id) }
    }
}

/// Identifiable payload driving native `UIActivityViewController` presentation.
public struct AssetSharePayload: Identifiable {
    public let id = UUID()
    public let activityItems: [Any]
    public let stagingDirectoryURL: URL?
    public let skippedNotice: String?

    public init(
        activityItems: [Any],
        stagingDirectoryURL: URL? = nil,
        skippedNotice: String? = nil
    ) {
        self.activityItems = activityItems
        self.stagingDirectoryURL = stagingDirectoryURL
        self.skippedNotice = skippedNotice
    }
}

/// Target describing a multi-select share session (Asset Group or Lesson attachments).
public struct AssetShareSelectionTarget: Identifiable, Equatable {
    public let id: String
    public let title: String
    public let assets: [MobileAssetSummary]

    public init(id: String = UUID().uuidString, title: String, assets: [MobileAssetSummary]) {
        self.id = id
        self.title = title
        self.assets = assets
    }
}

/// `@Observable` `@MainActor` controller coordinating quick file sharing, multi-select state,
/// friendly-filename staging, and temp directory cleanup across **Asset** details, **Timetable**,
/// **Asset Groups**, and **Lesson** attachments.
@Observable
public final class AssetShareController {
    public var activePayload: AssetSharePayload?
    public var errorMessage: String?
    public var skippedNotice: String?
    public var selection = AssetShareSelection()
    public private(set) var isPreparing = false

    public let stagingRootURL: URL
    private var activeStagingURL: URL?
    private var prepareGeneration: UInt64 = 0

    public static var defaultStagingRootURL: URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("CubbyAssetShareStaging", isDirectory: true)
    }

    public init(stagingRootURL: URL = AssetShareController.defaultStagingRootURL) {
        self.stagingRootURL = stagingRootURL
        AssetSharePreparation.scheduleStaleStagingCleanup(in: stagingRootURL)
    }

    @discardableResult
    public func shareAsset(_ asset: MobileAssetSummary, vaultURL: URL) async -> Bool {
        await shareAssets([asset], vaultURL: vaultURL)
    }

    @discardableResult
    public func shareAssets(_ assets: [MobileAssetSummary], vaultURL: URL) async -> Bool {
        guard !isPreparing else { return false }

        cleanupActiveStaging()
        errorMessage = nil
        skippedNotice = nil

        guard !assets.isEmpty else {
            errorMessage = "No files selected to share."
            return false
        }

        prepareGeneration &+= 1
        let generation = prepareGeneration
        isPreparing = true
        defer {
            if generation == prepareGeneration {
                isPreparing = false
            }
        }

        let result = await AssetSharePreparation.prepareItemsAsync(
            for: assets,
            vaultURL: vaultURL,
            stagingRootURL: stagingRootURL
        )

        guard generation == prepareGeneration else {
            AssetSharePreparation.cleanupStagingDirectory(result.stagingDirectoryURL)
            return false
        }

        guard result.hasShareableItems else {
            if let first = result.skippedAssets.first {
                errorMessage = result.skippedAssets.count == 1
                    ? "Cannot share \"\(first.title)\": \(first.reason)"
                    : "None of the selected files are available on this iPhone."
            } else {
                errorMessage = "No shareable files found."
            }
            return false
        }

        activeStagingURL = result.stagingDirectoryURL
        skippedNotice = result.skippedNotice
        activePayload = AssetSharePayload(
            activityItems: result.activityItems,
            stagingDirectoryURL: result.stagingDirectoryURL,
            skippedNotice: result.skippedNotice
        )

        CubbyLog.ui.info(
            "Prepared asset share batch files=\(result.fileURLs.count, privacy: .public) text=\(result.textItems.count, privacy: .public) skipped=\(result.skippedAssets.count, privacy: .public)"
        )
        return true
    }

    public func beginSelection(with assets: [MobileAssetSummary], preselectShareable: Bool = false) {
        if preselectShareable {
            selection.selectAll(from: assets)
        } else {
            selection.clear()
        }
    }

    public func toggleSelection(_ assetId: String) {
        selection.toggle(assetId)
    }

    public func selectAll(from assets: [MobileAssetSummary]) {
        selection.selectAll(from: assets)
    }

    public func clearSelection() {
        selection.clear()
    }

    @discardableResult
    public func shareSelected(from assets: [MobileAssetSummary], vaultURL: URL) async -> Bool {
        let chosen = selection.selectedAssets(from: assets)
        return await shareAssets(chosen, vaultURL: vaultURL)
    }

    public func completeCurrentShare() {
        prepareGeneration &+= 1
        isPreparing = false
        activePayload = nil
        cleanupActiveStaging()
    }

    public func clearError() {
        errorMessage = nil
    }

    public func clearSkippedNotice() {
        skippedNotice = nil
    }

    private func cleanupActiveStaging() {
        if let activeStagingURL {
            AssetSharePreparation.cleanupStagingDirectory(activeStagingURL)
            self.activeStagingURL = nil
        }
    }
}
