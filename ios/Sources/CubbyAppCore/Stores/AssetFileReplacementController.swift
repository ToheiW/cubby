import CubbyClient
import Foundation
import Observation
#if canImport(PhotosUI)
import PhotosUI
import SwiftUI
#endif

/// Scoped `@Observable` `@MainActor` controller coordinating **Asset** file replacement across
/// file/photo staging, `AssetDetailStore`, `ThumbnailService`, and `LibraryStore`
/// (`docs/standards/ios.md`), keeping `AssetDetailView` purely presentational.
@Observable
public final class AssetFileReplacementController {
    public struct PendingReplacement: Identifiable, Equatable {
        public let id: UUID
        public let preflight: AssetReplacementPreflight
        public let source: AssetReplacementSource
        public let cleanupDirectory: URL?

        public init(
            id: UUID = UUID(),
            preflight: AssetReplacementPreflight,
            source: AssetReplacementSource,
            cleanupDirectory: URL?
        ) {
            self.id = id
            self.preflight = preflight
            self.source = source
            self.cleanupDirectory = cleanupDirectory
        }
    }

    public let detailStore: AssetDetailStore
    public private(set) var isPreparingReplacement = false
    public private(set) var errorMessage: String?
    public var pendingReplacement: PendingReplacement?

    private let onInvalidateThumbnailPaths: (@MainActor ([String]) async -> Void)?
    private let onRefreshLibraryPreviews: (@MainActor () -> Void)?

    public init(
        detailStore: AssetDetailStore,
        onInvalidateThumbnailPaths: (@MainActor ([String]) async -> Void)? = nil,
        onRefreshLibraryPreviews: (@MainActor () -> Void)? = nil
    ) {
        self.detailStore = detailStore
        self.onInvalidateThumbnailPaths = onInvalidateThumbnailPaths
        self.onRefreshLibraryPreviews = onRefreshLibraryPreviews
    }

    convenience init(
        assetId: String,
        client: CubbyClient,
        environment: CubbyAppEnvironment
    ) {
        let store = AssetDetailStore(
            assetId: assetId,
            client: client,
            onVaultDidMutate: { [weak environment] in
                environment?.scheduleLiveRefresh()
            }
        )
        self.init(
            detailStore: store,
            onInvalidateThumbnailPaths: { [weak environment] paths in
                await environment?.thumbnailService.invalidate(paths: paths)
            },
            onRefreshLibraryPreviews: { [weak environment] in
                environment?.libraryStore?.bumpPreviewRevision()
            }
        )
    }

    public var isBusy: Bool {
        isPreparingReplacement || detailStore.isReplacingFile
    }

    public func clearError() {
        errorMessage = nil
    }

    public func recordPickerError(_ message: String) {
        errorMessage = message
    }

    /// Copies a security-scoped external file into a private temporary directory off `MainActor`
    /// (copy-only into the Vault) and runs `inspectAssetReplacement`.
    public func prepareFromImportedFile(_ url: URL) async {
        isPreparingReplacement = true
        errorMessage = nil
        defer { isPreparingReplacement = false }

        do {
            let staged = try await CubbyBlockingExecutor.run { () -> StagedPickedFile in
                let accessed = url.startAccessingSecurityScopedResource()
                defer {
                    if accessed {
                        url.stopAccessingSecurityScopedResource()
                    }
                }
                let stageDir = FileManager.default.temporaryDirectory
                    .appendingPathComponent("cubby-replace-stage-\(UUID().uuidString)", isDirectory: true)
                try FileManager.default.createDirectory(at: stageDir, withIntermediateDirectories: true)
                let filename = url.lastPathComponent.isEmpty ? "replacement" : url.lastPathComponent
                let destURL = stageDir.appendingPathComponent(filename, isDirectory: false)
                try FileManager.default.copyItem(at: url, to: destURL)
                return StagedPickedFile(fileURL: destURL, cleanupDirectory: stageDir)
            }
            await inspectStagedFile(staged)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    #if canImport(PhotosUI)
    /// Stages a single `PhotosPickerItem` to a temporary file off `MainActor` and runs
    /// `inspectAssetReplacement`.
    public func prepareFromPhoto(_ item: PhotosPickerItem) async {
        isPreparingReplacement = true
        errorMessage = nil
        defer { isPreparingReplacement = false }

        do {
            guard let staged = try await PickedPhotoFileStager.stageSingleImage(
                item,
                fallbackBasename: "replacement"
            ) else {
                errorMessage = "Could not load the selected photo."
                return
            }
            await inspectStagedFile(staged)
        } catch {
            errorMessage = error.localizedDescription
        }
    }
    #endif

    /// Executes the staged replacement through `AssetDetailStore`, invalidates thumbnail caches
    /// for both old and new paths, bumps Library preview revision, and removes temporary files.
    @discardableResult
    public func confirmReplacement(
        _ pending: PendingReplacement,
        resetPrepProgress: Bool
    ) async throws -> ReplaceAssetFileResult {
        let previousPath = detailStore.detail?.asset.localFilePath
        let result = try await detailStore.replaceFile(
            source: pending.source,
            resetPrepProgress: resetPrepProgress
        )
        let pathsToInvalidate = [previousPath, result.asset.localFilePath].compactMap { $0 }
        if !pathsToInvalidate.isEmpty {
            await onInvalidateThumbnailPaths?(pathsToInvalidate)
        }
        onRefreshLibraryPreviews?()
        return result
    }

    /// Cleans up the temporary staging directory associated with a dismissed replacement sheet.
    public func cleanupStagedDirectory(_ directory: URL?) async {
        guard let directory else { return }
        try? await CubbyBlockingExecutor.run {
            try? FileManager.default.removeItem(at: directory)
        }
    }

    public func dismissPendingReplacement() async {
        let directory = pendingReplacement?.cleanupDirectory
        pendingReplacement = nil
        await cleanupStagedDirectory(directory)
    }

    private func inspectStagedFile(_ staged: StagedPickedFile) async {
        let source = AssetReplacementSource.filePath(path: staged.fileURL.path)
        do {
            let preflight = try await detailStore.inspectReplacement(source: source)
            if let oldDirectory = pendingReplacement?.cleanupDirectory {
                await cleanupStagedDirectory(oldDirectory)
            }
            pendingReplacement = PendingReplacement(
                preflight: preflight,
                source: source,
                cleanupDirectory: staged.cleanupDirectory
            )
        } catch {
            await cleanupStagedDirectory(staged.cleanupDirectory)
            errorMessage = error.localizedDescription
        }
    }
}
