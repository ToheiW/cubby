import CubbyClient
import Foundation
#if canImport(PhotosUI)
import PhotosUI
import SwiftUI
#endif

/// Domain-neutral temporary file staging for single image selections picked via `PhotosPicker`
/// (shared by curriculum **Asset** replacement and **Photo Activity** cover selection).
public nonisolated struct StagedPickedFile: Sendable {
    public let fileURL: URL
    public let cleanupDirectory: URL

    public init(fileURL: URL, cleanupDirectory: URL) {
        self.fileURL = fileURL
        self.cleanupDirectory = cleanupDirectory
    }
}

#if canImport(PhotosUI)
private nonisolated struct StagedPickedImageTransfer: Transferable, Sendable {
    let fileURL: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            let ext = received.file.pathExtension.isEmpty ? "jpg" : received.file.pathExtension
            let destDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-picked-photo-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: destDir, withIntermediateDirectories: true)
            let rawName = received.file.lastPathComponent
            let filename = rawName.isEmpty ? "photo.\(ext)" : rawName
            let destURL = destDir.appendingPathComponent(filename, isDirectory: false)
            try FileManager.default.copyItem(at: received.file, to: destURL)
            return StagedPickedImageTransfer(fileURL: destURL)
        }
    }
}

enum PickedPhotoFileStager {
    /// Streams a single `PhotosPickerItem` to a temporary file URL off `MainActor` without
    /// modifying the original photo library asset.
    static func stageSingleImage(
        _ item: PhotosPickerItem,
        fallbackBasename: String = "photo"
    ) async throws -> StagedPickedFile? {
        if let transferred = try? await item.loadTransferable(type: StagedPickedImageTransfer.self) {
            return StagedPickedFile(
                fileURL: transferred.fileURL,
                cleanupDirectory: transferred.fileURL.deletingLastPathComponent()
            )
        }
        if let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty {
            let ext = item.supportedContentTypes.first?.preferredFilenameExtension ?? "jpg"
            return try await CubbyBlockingExecutor.run {
                let dir = FileManager.default.temporaryDirectory
                    .appendingPathComponent("cubby-picked-photo-\(UUID().uuidString)", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let destURL = dir.appendingPathComponent("\(fallbackBasename).\(ext)", isDirectory: false)
                try data.write(to: destURL, options: .atomic)
                return StagedPickedFile(fileURL: destURL, cleanupDirectory: dir)
            }
        }
        return nil
    }

    static func cleanup(_ staged: StagedPickedFile) async {
        await cleanupDirectory(staged.cleanupDirectory)
    }

    static func cleanupDirectory(_ directory: URL) async {
        try? await CubbyBlockingExecutor.run {
            try? FileManager.default.removeItem(at: directory)
        }
    }
}
#endif
