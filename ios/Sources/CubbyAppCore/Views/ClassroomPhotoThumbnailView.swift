import CubbyClient
import Foundation
import ImageIO
import SwiftUI
import UniformTypeIdentifiers
#if canImport(PhotosUI)
import PhotosUI
#endif

/// Off-MainActor bounded ImageIO thumbnail cache for **Classroom Photos** and Activity covers.
///
/// Always applies `kCGImageSourceCreateThumbnailWithTransform = true` so portrait/rotated iPhone
/// HEIC and JPEG captures render with their exact EXIF orientation without blocking `MainActor`.
actor ClassroomPhotoImageCache {
    static let shared = ClassroomPhotoImageCache()

    private struct CacheKey: Hashable, Sendable {
        let path: String
        let maxPixelSize: Int
    }

    private var entries: [CacheKey: CGImage] = [:]
    private var insertionOrder: [CacheKey] = []
    private let maxEntries = 256

    func image(forPath path: String, maxPixelSize: Int) async -> CGImage? {
        let clamped = max(64, maxPixelSize)
        let key = CacheKey(path: path, maxPixelSize: clamped)
        if let cached = entries[key] {
            return cached
        }

        let decoded: CGImage? = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let url = URL(fileURLWithPath: path)
                let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
                guard let source = CGImageSourceCreateWithURL(url as CFURL, sourceOptions) else {
                    continuation.resume(returning: nil)
                    return
                }
                let thumbOptions: [CFString: Any] = [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceShouldCacheImmediately: true,
                    kCGImageSourceThumbnailMaxPixelSize: clamped,
                ]
                let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary)
                continuation.resume(returning: cgImage)
            }
        }

        guard let decoded else { return nil }
        if entries[key] == nil {
            if insertionOrder.count >= maxEntries, let oldest = insertionOrder.first {
                insertionOrder.removeFirst()
                entries.removeValue(forKey: oldest)
            }
            insertionOrder.append(key)
        }
        entries[key] = decoded
        return decoded
    }
}

/// Fast, EXIF-aware thumbnail/photo view for managed **Classroom Photos** and Activity covers.
struct ClassroomPhotoThumbnailView: View {
    let localFilePath: String?
    let maxPixelSize: Int
    var contentMode: ContentMode = .fill
    var placeholderSymbol: String = "photo"

    @Environment(\.displayScale) private var displayScale
    @State private var loadedImage: CGImage?

    private struct LoadKey: Equatable {
        let path: String?
        let pixels: Int
    }

    private var loadKey: LoadKey {
        LoadKey(path: localFilePath, pixels: max(64, Int(ceil(CGFloat(maxPixelSize) * max(1, displayScale)))))
    }

    var body: some View {
        Group {
            if let loadedImage {
                Image(decorative: loadedImage, scale: max(1, displayScale))
                    .resizable()
                    .aspectRatio(contentMode: contentMode)
            } else {
                Rectangle()
                    .fill(CubbyTheme.tertiaryGroupedBackground)
                    .overlay {
                        Image(systemName: placeholderSymbol)
                            .font(.title3)
                            .foregroundStyle(.secondary.opacity(0.6))
                    }
            }
        }
        .task(id: loadKey) {
            guard let path = loadKey.path, !path.isEmpty else {
                loadedImage = nil
                return
            }
            let decoded = await ClassroomPhotoImageCache.shared.image(
                forPath: path,
                maxPixelSize: loadKey.pixels
            )
            guard !Task.isCancelled else { return }
            loadedImage = decoded
        }
    }
}

/// Calm metadata-preserving placeholder rendered for `MobilePhotoFileState.offloaded`
/// (*"Archived on MacBook"*) and `.pruned` (*"Archived externally"*) photos (`ADR-0020`).
struct ClassroomPhotoUnavailablePlaceholderView: View {
    enum Style {
        case tile
        case detail
    }

    let photo: MobileClassroomPhoto
    let style: Style

    private var availability: ClassroomPhotoActionAvailability {
        ClassroomPhotoActionAvailability(photo: photo)
    }

    var body: some View {
        let title = availability.placeholderTitle ?? "Unavailable"
        let symbol = availability.placeholderSystemImage ?? "photo"

        switch style {
        case .tile:
            Rectangle()
                .fill(CubbyTheme.secondaryGroupedBackground)
                .overlay {
                    VStack(spacing: 4) {
                        Image(systemName: symbol)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(.secondary)
                        Text(title)
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                            .lineLimit(2)
                        Text(photo.originalFilename)
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    .padding(.horizontal, 6)
                    .padding(.top, (!photo.tags.isEmpty || !photo.reportSelectedStudentIds.isEmpty) ? 22 : 6)
                    .padding(.bottom, 6)
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("\(title), \(photo.originalFilename)")

        case .detail:
            VStack(spacing: 12) {
                Image(systemName: symbol)
                    .font(.system(size: 36, weight: .medium))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)

                Text(title)
                    .font(.headline)
                    .foregroundStyle(.primary)

                if let detail = availability.placeholderDetail {
                    Text(detail)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 12)
                }

                Text(photo.originalFilename)
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .frame(maxWidth: .infinity)
            .frame(minHeight: 240, maxHeight: 320)
            .padding(20)
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(CubbyTheme.secondaryGroupedBackground)
            )
            .accessibilityElement(children: .combine)
        }
    }
}

#if canImport(PhotosUI)
/// Streams a single `PhotosPickerItem` directly to a temporary file URL (preserving original HEIC/JPEG
/// bytes and EXIF orientation without holding 50+ full-resolution images in memory simultaneously).
private nonisolated struct PickedImageTransferFile: Transferable, Sendable {
    let fileURL: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            let ext = received.file.pathExtension.isEmpty ? "jpg" : received.file.pathExtension
            let destDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-picker-transfer-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: destDir, withIntermediateDirectories: true)
            let rawName = received.file.lastPathComponent
            let filename = rawName.isEmpty ? "photo.\(ext)" : rawName
            let destURL = destDir.appendingPathComponent(filename)
            try FileManager.default.copyItem(at: received.file, to: destURL)
            return PickedImageTransferFile(fileURL: destURL)
        }
    }
}

/// Streams a batch of `PhotosPickerItem` selections sequentially into a temporary staging directory,
/// imports them into the Vault via `ClassPhotosStore`, and removes all temporary files afterwards.
enum ClassroomPhotosPickerImporter {
    struct StagedCoverFile: Sendable {
        let fileURL: URL
        let cleanupDirectory: URL
    }

    static func importItems(
        _ items: [PhotosPickerItem],
        activityId: String?,
        store: ClassPhotosStore,
        onProgress: (@MainActor (_ completed: Int, _ total: Int) -> Void)? = nil
    ) async throws -> (imported: [MobileClassroomPhoto], skippedDuplicateCount: Int) {
        guard !items.isEmpty else { return ([], 0) }

        let stageRoot = try await CubbyBlockingExecutor.run {
            let root = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-photos-picker-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            return root
        }

        do {
            var stagedURLs: [URL] = []
            stagedURLs.reserveCapacity(items.count)

            for (index, item) in items.enumerated() {
                if let transferred = try? await item.loadTransferable(type: PickedImageTransferFile.self) {
                    let sourceURL = transferred.fileURL
                    let destURL = try await CubbyBlockingExecutor.run {
                        let itemDir = stageRoot.appendingPathComponent("item-\(index)", isDirectory: true)
                        try FileManager.default.createDirectory(at: itemDir, withIntermediateDirectories: true)
                        let targetURL = itemDir.appendingPathComponent(sourceURL.lastPathComponent)
                        try FileManager.default.moveItem(at: sourceURL, to: targetURL)
                        try? FileManager.default.removeItem(at: sourceURL.deletingLastPathComponent())
                        return targetURL
                    }
                    stagedURLs.append(destURL)
                } else if let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty {
                    let ext = item.supportedContentTypes.first?.preferredFilenameExtension ?? "jpg"
                    let destURL = try await CubbyBlockingExecutor.run {
                        let itemDir = stageRoot.appendingPathComponent("item-\(index)", isDirectory: true)
                        try FileManager.default.createDirectory(at: itemDir, withIntermediateDirectories: true)
                        let targetURL = itemDir.appendingPathComponent("photo-\(index + 1).\(ext)")
                        try data.write(to: targetURL, options: .atomic)
                        return targetURL
                    }
                    stagedURLs.append(destURL)
                }
                onProgress?(index + 1, items.count)
            }

            let imported = try await store.importStagedPhotoFiles(activityId: activityId, fileURLs: stagedURLs)
            let skippedDuplicateCount = max(0, stagedURLs.count - imported.count)
            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: stageRoot)
            }
            return (imported, skippedDuplicateCount)
        } catch {
            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: stageRoot)
            }
            throw error
        }
    }

    static func stageSingleCover(
        _ item: PhotosPickerItem
    ) async throws -> StagedCoverFile? {
        if let transferred = try? await item.loadTransferable(type: PickedImageTransferFile.self) {
            return StagedCoverFile(
                fileURL: transferred.fileURL,
                cleanupDirectory: transferred.fileURL.deletingLastPathComponent()
            )
        }
        if let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty {
            let ext = item.supportedContentTypes.first?.preferredFilenameExtension ?? "jpg"
            return try await CubbyBlockingExecutor.run {
                let dir = FileManager.default.temporaryDirectory
                    .appendingPathComponent("cubby-cover-picker-\(UUID().uuidString)", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let destURL = dir.appendingPathComponent("cover.\(ext)")
                try data.write(to: destURL, options: .atomic)
                return StagedCoverFile(fileURL: destURL, cleanupDirectory: dir)
            }
        }
        return nil
    }

    static func cleanupStagedCover(_ staged: StagedCoverFile) async {
        let dir = staged.cleanupDirectory
        try? await CubbyBlockingExecutor.run {
            try? FileManager.default.removeItem(at: dir)
        }
    }
}
#endif
